//! Room WebSocket integration tests: two real clients against an in-process server.

mod common;

use sameframe_server::util::now_ms;
use serde_json::{Value, json};

fn find<'a>(msgs: &'a [Value], t: &str) -> Option<&'a Value> {
    msgs.iter().find(|m| m["t"] == t)
}

#[tokio::test]
async fn two_users_sync_playback_queue_and_chat() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (alice, alice_id) = app.user(&admin, "alice", json!({})).await;
    let (bob, bob_id) = app.user(&admin, "bob", json!({})).await;
    let room = alice.create_room("Movie night").await;

    // --- hello / presence
    let (mut a, hello) = alice.ws(&room).await;
    assert_eq!(hello["self"]["userId"], alice_id);
    assert_eq!(hello["self"]["role"], "owner");
    assert_eq!(hello["self"]["perms"]["control"], true);
    assert_eq!(hello["room"]["name"], "Movie night");
    assert_eq!(hello["playback"]["media"], Value::Null);
    assert_eq!(hello["playback"]["seq"], 0);
    assert!(hello["now"].as_i64().unwrap() > 0);
    assert_eq!(hello["members"].as_array().unwrap().len(), 1);

    let (mut b, hello) = bob.ws(&room).await;
    assert_eq!(hello["self"]["role"], "member");
    assert_eq!(hello["members"].as_array().unwrap().len(), 2);
    assert_eq!(hello["bans"], json!([]));
    let members = a.recv_t("members").await;
    assert_eq!(members["members"].as_array().unwrap().len(), 2);
    let joined = a.recv_t("chat").await;
    assert_eq!(joined["message"]["kind"], "system");
    assert_eq!(joined["message"]["text"], "bob joined");

    // --- live room numbers show up in REST
    let (_, info) = alice.get(&format!("/api/rooms/{room}")).await;
    assert_eq!(info["room"]["online"], 2);

    // --- clock sync
    b.send(json!({ "t": "ping", "c": 1234.5 })).await;
    let pong = b.recv_t("pong").await;
    assert_eq!(pong["c"], 1234.5);
    assert!((pong["s"].as_i64().unwrap() - now_ms()).abs() < 2000);

    // --- queue.add into an idle room starts it with the lead-in
    let before = now_ms();
    a.send(json!({ "t": "queue.add", "url": "https://cdn.example.com/one.mp4" }))
        .await;
    for ws in [&mut a, &mut b] {
        let m = ws.recv_t("playback").await;
        assert_eq!(m["cause"], "media");
        assert_eq!(m["by"], alice_id);
        let p = &m["playback"];
        assert_eq!(p["seq"], 1);
        assert_eq!(p["playing"], true);
        assert_eq!(p["position"], 0.0);
        assert_eq!(p["media"]["source"], "direct");
        assert_eq!(p["media"]["title"], "one");
        assert_eq!(p["media"]["addedBy"]["id"], alice_id);
        let at = p["at"].as_i64().unwrap();
        assert!(
            at >= before + 1500 && at <= now_ms() + 1500,
            "lead-in at={at}"
        );
    }
    let (_, info) = alice.get(&format!("/api/rooms/{room}")).await;
    assert_eq!(info["room"]["nowPlaying"]["title"], "one");

    // --- pause from bob reaches both, with seq + 1 and at = server time
    let t0 = now_ms();
    b.send(json!({ "t": "pause", "position": 3.25, "seq": 1 }))
        .await;
    for ws in [&mut a, &mut b] {
        let m = ws.recv_t("playback").await;
        assert_eq!(m["cause"], "pause");
        assert_eq!(m["by"], bob_id);
        assert_eq!(m["playback"]["seq"], 2);
        assert_eq!(m["playback"]["playing"], false);
        assert_eq!(m["playback"]["position"], 3.25);
        let at = m["playback"]["at"].as_i64().unwrap();
        assert!(at >= t0 && at <= now_ms());
    }

    // --- dedupe: the same pause again is dropped; nothing is broadcast
    b.send(json!({ "t": "pause", "position": 3.3, "seq": 2 }))
        .await;
    let seen = b.barrier(1).await;
    assert!(find(&seen, "playback").is_none(), "{seen:?}");

    // --- seek and play from alice
    a.send(json!({ "t": "seek", "position": 60.0, "seq": 2 }))
        .await;
    let m = b.recv_t("playback").await;
    assert_eq!(
        (m["cause"].as_str(), m["playback"]["seq"].as_u64()),
        (Some("seek"), Some(3))
    );
    assert_eq!(m["playback"]["position"], 60.0);
    a.send(json!({ "t": "play", "position": 60.0, "seq": 3 }))
        .await;
    let m = b.recv_t("playback").await;
    assert_eq!(m["cause"], "play");
    assert_eq!(m["playback"]["playing"], true);
    assert_eq!(m["playback"]["seq"], 4);

    // --- stale seq: bob still thinks seq is 3 → silently dropped
    b.send(json!({ "t": "seek", "position": 10.0, "seq": 3 }))
        .await;
    let seen = b.barrier(2).await;
    assert!(find(&seen, "playback").is_none(), "{seen:?}");

    // --- meta fills in an unknown duration without moving the playhead
    let media_id = m["playback"]["media"]["id"].as_str().unwrap().to_owned();
    b.send(json!({ "t": "meta", "mediaId": media_id, "duration": 600.0 }))
        .await;
    let m = a
        .recv_until(|m| m["t"] == "playback" && m["playback"]["seq"] == 5)
        .await;
    assert_eq!(m["cause"], "media");
    assert_eq!(m["playback"]["position"], 60.0);
    assert_eq!(m["playback"]["media"]["duration"], 600.0);

    // --- revoke bob's control: he is told, and his commands are refused
    a.send(json!({ "t": "member.perms", "userId": bob_id, "overrides": { "control": false } }))
        .await;
    let me = b.recv_t("self").await;
    assert_eq!(me["self"]["perms"]["control"], false);
    assert_eq!(me["self"]["perms"]["chat"], true);
    let members = a.recv_t("members").await;
    let bob_member = members["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["user"]["id"] == bob_id)
        .unwrap();
    assert_eq!(bob_member["overrides"]["control"], false);
    assert_eq!(bob_member["perms"]["control"], false);
    b.send(json!({ "t": "pause", "position": 61.0, "seq": 5, "id": 77 }))
        .await;
    let err = b.recv_t("error").await;
    assert_eq!(err["code"], "forbidden");
    assert_eq!(err["re"], 77);

    // --- queue: add (last), then skip to it
    b.send(json!({ "t": "queue.add", "url": "https://cdn.example.com/two.mp3", "mode": "last" }))
        .await;
    let q = a.recv_t("queue").await;
    assert_eq!(q["queue"].as_array().unwrap().len(), 1);
    assert_eq!(q["queue"][0]["kind"], "audio");
    assert_eq!(q["queue"][0]["addedBy"]["id"], bob_id);
    let line = a.recv_t("chat").await;
    assert_eq!(line["message"]["text"], "bob queued two");
    b.send(json!({ "t": "queue.next" })).await;
    let m = a
        .recv_until(|m| m["t"] == "playback" && m["by"] == bob_id)
        .await;
    assert_eq!(m["cause"], "media");
    assert_eq!(m["playback"]["media"]["title"], "two");
    assert_eq!(m["playback"]["seq"], 6);
    let q = a.recv_t("queue").await;
    assert_eq!(q["queue"], json!([]));

    // --- library files are not available yet
    a.send(json!({ "t": "queue.add", "fileId": "nope", "id": 5 }))
        .await;
    let err = a.recv_t("error").await;
    assert_eq!(
        (err["code"].as_str(), err["re"].as_u64()),
        (Some("not_found"), Some(5))
    );

    // --- chat
    b.send(json!({ "t": "chat", "text": "hello there" })).await;
    for ws in [&mut a, &mut b] {
        let c = ws
            .recv_until(|m| m["t"] == "chat" && m["message"]["kind"] == "user")
            .await;
        assert_eq!(c["message"]["text"], "hello there");
        assert_eq!(c["message"]["user"]["id"], bob_id);
    }

    // --- malformed input gets an error, not a disconnect
    b.send(json!({ "t": "no.such.thing", "id": 3 })).await;
    let err = b.recv_t("error").await;
    assert_eq!(
        (err["code"].as_str(), err["re"].as_u64()),
        (Some("bad_request"), Some(3))
    );

    // --- a fresh connection sees the current state
    let (_, hello) = bob.ws(&room).await;
    assert_eq!(hello["playback"]["seq"], 6);
    assert_eq!(hello["playback"]["media"]["title"], "two");
    assert!(hello["chat"].as_array().unwrap().len() >= 3);
    assert_eq!(hello["self"]["perms"]["control"], false);
}

#[tokio::test]
async fn own_rapid_seeks_are_all_applied() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (bob, _) = app.user(&admin, "bob", json!({})).await;
    let room = admin.create_room("Room").await;
    let (mut a, hello) = admin.ws(&room).await;
    let (mut b, _) = bob.ws(&room).await;
    assert_eq!(hello["playback"]["seq"], 0);
    a.send(json!({ "t": "queue.add", "url": "https://cdn.example.com/one.mp4" }))
        .await;
    let m = a.recv_t("playback").await;
    let seq = m["playback"]["seq"].as_u64().unwrap();
    b.recv_t("playback").await;

    // Three seeks back-to-back, all carrying the seq of the last broadcast.
    for pos in [30.0, 40.0, 50.0] {
        a.send(json!({ "t": "seek", "position": pos, "seq": seq }))
            .await;
    }
    for (i, pos) in [30.0, 40.0, 50.0].into_iter().enumerate() {
        let m = b.recv_t("playback").await;
        assert_eq!(m["cause"], "seek");
        assert_eq!(m["playback"]["position"], pos);
        assert_eq!(m["playback"]["seq"], seq + 1 + i as u64);
    }
}

#[tokio::test]
async fn kick_ban_and_refused_upgrade() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (alice, _) = app.user(&admin, "alice", json!({})).await;
    let (bob, bob_id) = app.user(&admin, "bob", json!({})).await;
    let room = alice.create_room("Room").await;

    // Upgrades need a matching Origin.
    assert_eq!(bob.ws_refused(&room, false).await, 403);
    assert_eq!(bob.ws_refused("nope", true).await, 404);
    assert_eq!(app.client().ws_refused(&room, true).await, 401);

    let (mut a, _) = alice.ws(&room).await;
    let (mut b, _) = bob.ws(&room).await;
    let (mut b2, _) = bob.ws(&room).await; // second tab
    a.recv_t("members").await;

    // Members cannot kick.
    b.send(json!({ "t": "member.kick", "userId": "whoever", "id": 1 }))
        .await;
    assert_eq!(b.recv_t("error").await["code"], "forbidden");

    // Kick closes every connection of the target with 4001.
    a.send(json!({ "t": "member.kick", "userId": bob_id }))
        .await;
    for ws in [&mut b, &mut b2] {
        let (seen, code) = ws.closed().await;
        assert_eq!(find(&seen, "kicked").unwrap()["reason"], "kick");
        assert_eq!(code, Some(4001));
    }
    a.recv_until(|m| m["t"] == "chat" && m["message"]["text"] == "bob was kicked")
        .await;

    // Kicked users may rejoin.
    let (mut b, _) = bob.ws(&room).await;

    // Ban: closed with 4001, ban list updated, upgrades refused afterwards.
    a.send(json!({ "t": "member.ban", "userId": bob_id })).await;
    let (seen, code) = b.closed().await;
    assert_eq!(find(&seen, "kicked").unwrap()["reason"], "ban");
    assert_eq!(code, Some(4001));
    let bans = a.recv_t("bans").await;
    assert_eq!(bans["bans"][0]["id"], bob_id);
    assert_eq!(bob.ws_refused(&room, true).await, 403);
    let (_, v) = bob.get(&format!("/api/rooms/{room}")).await;
    assert_eq!(v["banned"], true);

    // Unban lets them back in.
    a.send(json!({ "t": "member.unban", "userId": bob_id }))
        .await;
    let bans = a.recv_t("bans").await;
    assert_eq!(bans["bans"], json!([]));
    // The unban is persisted asynchronously; retry briefly.
    let mut joined = false;
    for _ in 0..50 {
        if bob.get(&format!("/api/rooms/{room}")).await.1["banned"] == false {
            joined = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(joined);
    let (_b, _) = bob.ws(&room).await;

    // Deleting the room kicks everyone.
    assert_eq!(
        alice.delete(&format!("/api/rooms/{room}")).await.0.as_u16(),
        204
    );
    let (seen, code) = a.closed().await;
    assert_eq!(find(&seen, "kicked").unwrap()["reason"], "room_deleted");
    assert_eq!(code, Some(4001));
}

/// A ban counts from the moment it is announced, not once it reached the database: nobody
/// gets back in by reconnecting at once. The test holds the database's write lock, so the
/// ban cannot have been stored when the reconnect arrives.
#[tokio::test]
async fn a_ban_holds_before_it_is_stored() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (alice, _) = app.user(&admin, "alice", json!({})).await;
    let (bob, bob_id) = app.user(&admin, "bob", json!({})).await;
    let room = alice.create_room("Room").await;
    let path = format!("/api/rooms/{room}");
    let (mut a, _) = alice.ws(&room).await;
    let (mut b, _) = bob.ws(&room).await;
    a.recv_until(|m| m["t"] == "members" && m["members"][1].is_object())
        .await;

    let lock = app.state.db.begin_with("BEGIN IMMEDIATE").await.unwrap();
    a.send(json!({ "t": "member.ban", "userId": bob_id })).await;
    b.recv_t("kicked").await;
    assert_eq!(bob.ws_refused(&room, true).await, 403);
    assert_eq!(bob.get(&path).await.1["banned"], true);
    // The same goes for lifting it.
    a.send(json!({ "t": "member.unban", "userId": bob_id }))
        .await;
    a.recv_until(|m| m["t"] == "bans" && m["bans"] == json!([]))
        .await;
    assert_eq!(bob.get(&path).await.1["banned"], false);
    let (_b, _) = bob.ws(&room).await;
    lock.rollback().await.unwrap();
}

#[tokio::test]
async fn locked_rooms_and_account_changes_close_sockets() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (alice, _) = app.user(&admin, "alice", json!({})).await;
    let (bob, bob_id) = app.user(&admin, "bob", json!({})).await;
    let (carol, _) = app.user(&admin, "carol", json!({})).await;
    let room = alice.create_room("Room").await;

    let (mut a, _) = alice.ws(&room).await;
    let (mut b, _) = bob.ws(&room).await;

    // Locking through the WebSocket: known members may still enter, strangers may not.
    a.send(json!({ "t": "room.update", "settings": { "locked": true } }))
        .await;
    let r = b.recv_t("room").await;
    assert_eq!(r["room"]["settings"]["locked"], true);
    a.barrier(1).await;
    assert_eq!(carol.ws_refused(&room, true).await, 403);
    let (_b2, _) = bob.ws(&room).await;
    // Admins may always enter.
    let (_adm, hello) = admin.ws(&room).await;
    assert_eq!(hello["self"]["isAdmin"], true);
    assert!(hello["self"]["perms"]["control"].as_bool().unwrap());

    // Profile changes refresh the member list.
    bob.patch("/api/auth/me", json!({ "displayName": "Robert" }))
        .await;
    loop {
        let m = a.recv_t("members").await;
        if m["members"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["user"]["name"] == "Robert")
        {
            break;
        }
    }

    // Disabling an account closes its sockets with 4002.
    let (s, _) = admin
        .patch(
            &format!("/api/admin/users/{bob_id}"),
            json!({ "disabled": true }),
        )
        .await;
    assert_eq!(s.as_u16(), 200);
    let (seen, code) = b.closed().await;
    assert_eq!(find(&seen, "kicked").unwrap()["reason"], "account_disabled");
    assert_eq!(code, Some(4002));
}

#[tokio::test]
async fn logout_signs_out_that_session_only() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (alice, _) = app.user(&admin, "alice", json!({})).await;
    let mut alice_phone = app.client();
    alice_phone.login("alice", "password-123").await;
    let room = alice.create_room("Room").await;

    let (mut desk, _) = alice.ws(&room).await;
    let (mut phone, _) = alice_phone.ws(&room).await;
    let (s, _, _) = alice_phone
        .send(reqwest::Method::POST, "/api/auth/logout", None)
        .await;
    assert_eq!(s.as_u16(), 204);
    let (seen, code) = phone.closed().await;
    assert_eq!(find(&seen, "kicked").unwrap()["reason"], "signed_out");
    assert_eq!(code, Some(4002));
    // The desktop session is untouched.
    desk.send(json!({ "t": "ping", "c": 1 })).await;
    assert_eq!(desk.recv_t("pong").await["c"], 1);
}

#[tokio::test]
async fn per_connection_rate_limits() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let room = admin.create_room("Room").await;
    let (mut a, _) = admin.ws(&room).await;
    for i in 0..6 {
        a.send(json!({ "t": "chat", "text": format!("m{i}"), "id": i }))
            .await;
    }
    let err = a.recv_t("error").await;
    assert_eq!(err["code"], "rate_limited");
    assert_eq!(err["re"], 5);
    // The connection stays usable.
    a.send(json!({ "t": "ping", "c": 1 })).await;
    a.recv_t("pong").await;
}

#[tokio::test]
async fn connections_per_user_are_capped() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (alice, _) = app.user(&admin, "alice", json!({})).await;
    let room = admin.create_room("Room").await;
    let (mut watcher, _) = admin.ws(&room).await;

    let mut tabs = Vec::new();
    for _ in 0..8 {
        tabs.push(alice.ws(&room).await.0);
    }
    watcher.barrier(1).await;
    // A ninth tab pushes out the oldest one, which must not reconnect (4001).
    let (mut newest, hello) = alice.ws(&room).await;
    let me = hello["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["user"]["name"] == "alice")
        .unwrap()
        .clone();
    assert_eq!(me["connections"], 8);
    let (seen, code) = tabs[0].closed().await;
    assert_eq!(
        find(&seen, "kicked").unwrap()["reason"],
        "too_many_connections"
    );
    assert_eq!(code, Some(4001));
    // The others stay usable, and nobody saw a chat line about it.
    for ws in [&mut tabs[7], &mut newest] {
        ws.send(json!({ "t": "ping", "c": 7 })).await;
        assert_eq!(ws.recv_t("pong").await["c"], 7);
    }
    let seen = watcher.barrier(2).await;
    assert!(!seen.iter().any(|m| m["t"] == "chat"), "{seen:?}");
}

// ------------------------------------------------------------------ calls and reactions

#[tokio::test]
async fn call_signalling_between_participants() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (alice, alice_id) = app.user(&admin, "alice", json!({})).await;
    let (bob, bob_id) = app.user(&admin, "bob", json!({})).await;
    let (carol, _) = app.user(&admin, "carol", json!({})).await;
    let room = alice.create_room("Call").await;
    let (mut a, hello) = alice.ws(&room).await;
    assert_eq!(hello["call"], json!({ "peers": [], "max": 8 }));
    assert_eq!(hello["self"]["perms"]["call"], true);
    let (mut b, _) = bob.ws(&room).await;
    let (mut c, _) = carol.ws(&room).await;

    // --- alice joins: rtc.joined to her, rtc.peer to the room (default STUN server)
    a.send(json!({ "t": "rtc.join", "audio": true, "video": false }))
        .await;
    let joined = a.recv_t("rtc.joined").await;
    let pa = joined["self"].as_str().unwrap().to_owned();
    assert_eq!(joined["peers"], json!([]));
    assert_eq!(
        joined["iceServers"],
        json!([{ "urls": "stun:stun.l.google.com:19302" }])
    );
    for ws in [&mut a, &mut b, &mut c] {
        let p = ws.recv_t("rtc.peer").await;
        assert_eq!(p["peer"]["peerId"], pa);
        assert_eq!(p["peer"]["user"]["id"], alice_id);
        assert_eq!(
            (p["peer"]["audio"].as_bool(), p["peer"]["video"].as_bool()),
            (Some(true), Some(false))
        );
    }

    // --- bob joins and is told to call alice
    b.send(json!({ "t": "rtc.join", "audio": true, "video": true }))
        .await;
    let joined = b.recv_t("rtc.joined").await;
    let pb = joined["self"].as_str().unwrap().to_owned();
    assert_ne!(pa, pb);
    assert_eq!(joined["peers"][0]["peerId"], pa);
    assert_eq!(joined["peers"].as_array().unwrap().len(), 1);
    let p = a.recv_t("rtc.peer").await;
    assert_eq!(
        (
            p["peer"]["peerId"].as_str(),
            p["peer"]["user"]["id"].as_str()
        ),
        (Some(pb.as_str()), Some(bob_id.as_str()))
    );

    // --- a ~10 KB offer one way, the answer the other way, relayed untouched
    let sdp = format!(
        "v=0\r\n{}",
        "a=candidate:1 1 udp 2122260223 10.0.0.1 5000 typ host\r\n".repeat(190)
    );
    assert!(sdp.len() > 10_000);
    let offer = json!({ "description": { "sdp": sdp, "type": "offer" } });
    a.send(json!({ "t": "rtc.signal", "to": pb, "data": offer }))
        .await;
    let m = b.recv_t("rtc.signal").await;
    assert_eq!(m["from"], pa);
    assert_eq!(m["data"], offer);
    let answer =
        json!({ "description": { "sdp": sdp.replace("offer", "answer"), "type": "answer" } });
    b.send(json!({ "t": "rtc.signal", "to": pa, "data": answer }))
        .await;
    let m = a.recv_t("rtc.signal").await;
    assert_eq!(m["from"], pb);
    assert_eq!(m["data"], answer);
    let candidate = json!({ "candidate": { "candidate": "candidate:2 1 udp 1 1.2.3.4 9 typ srflx", "sdpMid": "0", "sdpMLineIndex": 0 } });
    b.send(json!({ "t": "rtc.signal", "to": pa, "data": candidate }))
        .await;
    assert_eq!(a.recv_t("rtc.signal").await["data"], candidate);

    // --- carol, not in the call, sees peers but never signals; hers are dropped
    c.send(json!({ "t": "rtc.signal", "to": pa, "data": candidate }))
        .await;
    let seen = c.barrier(1).await;
    assert_eq!(
        seen.iter().filter(|m| m["t"] == "rtc.peer").count(),
        1,
        "{seen:?}"
    );
    assert!(find(&seen, "rtc.signal").is_none());
    let seen = a.barrier(2).await;
    assert!(find(&seen, "rtc.signal").is_none(), "{seen:?}");
    let (_, hello) = carol.ws(&room).await;
    assert_eq!(hello["call"]["peers"].as_array().unwrap().len(), 2);

    // --- oversized signalling data is refused
    let big = json!({ "description": { "sdp": "x".repeat(40 * 1024), "type": "offer" } });
    a.send(json!({ "t": "rtc.signal", "to": pb, "data": big, "id": 3 }))
        .await;
    let err = a.recv_t("error").await;
    assert_eq!(
        (err["code"].as_str(), err["re"].as_u64()),
        (Some("bad_request"), Some(3))
    );
    let seen = b.barrier(4).await;
    assert!(find(&seen, "rtc.signal").is_none());

    // --- mic off, then revoking bob's `call` takes him out
    a.send(json!({ "t": "rtc.state", "audio": false, "video": false }))
        .await;
    let p = b.recv_t("rtc.peer").await;
    assert_eq!(
        (p["peer"]["peerId"].as_str(), p["peer"]["audio"].as_bool()),
        (Some(pa.as_str()), Some(false))
    );
    a.send(json!({ "t": "member.perms", "userId": bob_id, "overrides": { "call": false } }))
        .await;
    let me = b.recv_t("self").await;
    assert_eq!(me["self"]["perms"]["call"], false);
    assert_eq!(b.recv_t("rtc.left").await["reason"], "forbidden");
    assert_eq!(a.recv_t("rtc.peer.gone").await["peerId"], pb);
    b.send(json!({ "t": "rtc.join", "audio": true, "video": true, "id": 5 }))
        .await;
    let err = b.recv_t("error").await;
    assert_eq!(
        (err["code"].as_str(), err["re"].as_u64()),
        (Some("forbidden"), Some(5))
    );

    // --- closing alice's socket ends her session
    drop(a);
    c.recv_until(|m| m["t"] == "rtc.peer.gone" && m["peerId"] == pa)
        .await;
}

#[tokio::test]
async fn signalling_has_its_own_rate_limit() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (bob, _) = app.user(&admin, "bob", json!({})).await;
    let room = admin.create_room("Room").await;
    let (mut a, _) = admin.ws(&room).await;
    let (mut b, _) = bob.ws(&room).await;
    a.send(json!({ "t": "rtc.join", "audio": true, "video": true }))
        .await;
    a.recv_t("rtc.joined").await;
    b.send(json!({ "t": "rtc.join", "audio": true, "video": true }))
        .await;
    let pb = b.recv_t("rtc.joined").await["self"]
        .as_str()
        .unwrap()
        .to_owned();

    // A burst of ICE trickle: all relayed, no error.
    for i in 0..100 {
        let data = json!({ "candidate": { "candidate": format!("candidate:{i} 1 udp 1 10.0.0.1 {i} typ host") } });
        a.send(json!({ "t": "rtc.signal", "to": pb, "data": data, "id": i }))
            .await;
    }
    for i in 0..100 {
        let m = b.recv_t("rtc.signal").await;
        let text = m["data"]["candidate"]["candidate"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(text.starts_with(&format!("candidate:{i} ")), "{text}");
    }
    // ...and it did not use up the general allowance: 29 more messages in the same second.
    for i in 0..29 {
        a.send(json!({ "t": "ping", "c": i })).await;
    }
    let mut seen = Vec::new();
    for _ in 0..29 {
        let m = a
            .recv_until(|m| m["t"] == "pong" || m["t"] == "error")
            .await;
        seen.push(m);
    }
    assert!(seen.iter().all(|m| m["t"] == "pong"), "{seen:?}");

    // Forty quick chat messages are throttled.
    for i in 0..40 {
        b.send(json!({ "t": "chat", "text": format!("m{i}"), "id": 1000 + i }))
            .await;
    }
    let mut limited = 0;
    loop {
        let m = b.recv().await;
        if m["t"] == "error" {
            assert_eq!(m["code"], "rate_limited");
            limited += 1;
            if m["re"] == 1039 {
                break;
            }
        }
    }
    assert!(limited >= 35, "{limited}");
}

#[tokio::test]
async fn reactions_round_trip() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (bob, bob_id) = app.user(&admin, "bob", json!({})).await;
    let room = admin.create_room("Room").await;
    let (mut a, _) = admin.ws(&room).await;
    let (mut b, _) = bob.ws(&room).await;

    b.send(json!({ "t": "react", "emoji": "\u{2764}" })).await;
    for ws in [&mut a, &mut b] {
        let m = ws.recv_t("reaction").await;
        assert_eq!(
            m,
            json!({ "t": "reaction", "userId": bob_id, "emoji": "❤️" })
        );
    }
    b.send(json!({ "t": "react", "emoji": "🙂", "id": 1 }))
        .await;
    let err = b.recv_t("error").await;
    assert_eq!(
        (err["code"].as_str(), err["re"].as_u64()),
        (Some("bad_request"), Some(1))
    );
    // No chat line, nothing stored.
    let (_, hello) = bob.ws(&room).await;
    assert!(
        hello["chat"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["kind"] == "system")
    );

    // 5 per 3 s.
    for i in 0..6 {
        a.send(json!({ "t": "react", "emoji": "🎉", "id": 10 + i }))
            .await;
    }
    let err = a.recv_t("error").await;
    assert_eq!(
        (err["code"].as_str(), err["re"].as_u64()),
        (Some("rate_limited"), Some(15))
    );
}

#[tokio::test]
async fn default_call_and_ice_servers_from_env() {
    let app = common::spawn_with_env(&[
        ("SAMEFRAME_CALL_MAX", "2"),
        (
            "SAMEFRAME_ICE_SERVERS",
            r#"[{"urls":["stun:stun.example.org:3478"]}]"#,
        ),
        (
            "SAMEFRAME_TURN_URLS",
            "turn:turn.example.org:3478?transport=udp,turns:turn.example.org:5349",
        ),
        ("SAMEFRAME_TURN_SECRET", "coturn-shared-secret"),
    ])
    .await;
    let admin = app.admin().await;
    let (alice, alice_id) = app.user(&admin, "alice", json!({})).await;
    let (bob, _) = app.user(&admin, "bob", json!({})).await;
    let (carol, _) = app.user(&admin, "carol", json!({})).await;

    // --- REST: defaultCall on create, get and patch
    let (s, v) = alice
        .post(
            "/api/rooms",
            json!({ "name": "Quiet", "settings": { "defaultCall": false } }),
        )
        .await;
    assert_eq!(s, reqwest::StatusCode::CREATED, "{v}");
    assert_eq!(v["room"]["settings"]["defaultCall"], false);
    let room = v["room"]["id"].as_str().unwrap().to_owned();
    let (_, v) = alice.get(&format!("/api/rooms/{room}")).await;
    assert_eq!(v["room"]["settings"]["defaultCall"], false);
    let (_, hello) = bob.ws(&room).await;
    assert_eq!(hello["self"]["perms"]["call"], false);
    assert_eq!(hello["room"]["settings"]["defaultCall"], false);
    let (s, v) = alice
        .patch(
            &format!("/api/rooms/{room}"),
            json!({ "settings": { "defaultCall": true } }),
        )
        .await;
    assert_eq!(s, reqwest::StatusCode::OK, "{v}");
    assert_eq!(v["room"]["settings"]["defaultCall"], true);
    let other = alice.create_room("Default").await;
    let (_, v) = alice.get(&format!("/api/rooms/{other}")).await;
    assert_eq!(v["room"]["settings"]["defaultCall"], true);

    // --- ICE servers: configured list plus fresh TURN credentials for this user
    let (mut a, hello) = alice.ws(&room).await;
    assert_eq!(hello["call"]["max"], 2);
    let before = now_ms() / 1000;
    a.send(json!({ "t": "rtc.join", "audio": true, "video": false }))
        .await;
    let joined = a.recv_t("rtc.joined").await;
    let after = now_ms() / 1000;
    let ice = joined["iceServers"].as_array().unwrap();
    assert_eq!(ice.len(), 2, "{ice:?}");
    assert_eq!(ice[0], json!({ "urls": ["stun:stun.example.org:3478"] }));
    assert_eq!(
        ice[1]["urls"],
        json!([
            "turn:turn.example.org:3478?transport=udp",
            "turns:turn.example.org:5349"
        ])
    );
    let username = ice[1]["username"].as_str().unwrap();
    let (expiry, uid) = username.split_once(':').unwrap();
    assert_eq!(uid, alice_id);
    let expiry: i64 = expiry.parse().unwrap();
    assert!(
        expiry >= before + 12 * 3600 && expiry <= after + 12 * 3600,
        "{expiry}"
    );
    let credential = ice[1]["credential"].as_str().unwrap();
    assert_eq!(credential.len(), 28, "base64 of a 20-byte SHA-1 MAC");
    assert_eq!(
        credential,
        sameframe_server::ice::turn_credential("coturn-shared-secret", &alice_id, expiry).1
    );

    // --- the cap: a third person is turned away
    let (mut b, _) = bob.ws(&room).await;
    b.send(json!({ "t": "rtc.join", "audio": true, "video": false }))
        .await;
    b.recv_t("rtc.joined").await;
    let (mut c, _) = carol.ws(&room).await;
    c.send(json!({ "t": "rtc.join", "audio": true, "video": false }))
        .await;
    assert_eq!(c.recv_t("rtc.left").await["reason"], "full");

    // --- a second tab of bob takes his session over
    let (mut b2, hello) = bob.ws(&room).await;
    let old = hello["call"]["peers"][1]["peerId"]
        .as_str()
        .unwrap()
        .to_owned();
    b2.send(json!({ "t": "rtc.join", "audio": true, "video": true }))
        .await;
    let joined = b2.recv_t("rtc.joined").await;
    assert_ne!(joined["self"], old);
    assert_eq!(b.recv_t("rtc.left").await["reason"], "moved");
    assert_eq!(a.recv_t("rtc.peer.gone").await["peerId"], old);
    assert_eq!(a.recv_t("rtc.peer").await["peer"]["peerId"], joined["self"]);

    // --- turning the default off removes plain members from the call
    let (s, _) = alice
        .patch(
            &format!("/api/rooms/{room}"),
            json!({ "settings": { "defaultCall": false } }),
        )
        .await;
    assert_eq!(s, reqwest::StatusCode::OK);
    assert_eq!(b2.recv_t("rtc.left").await["reason"], "forbidden");
    assert_eq!(a.recv_t("rtc.peer.gone").await["peerId"], joined["self"]);
}

#[tokio::test]
async fn player_reported_title_replaces_youtube_placeholder() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (alice, alice_id) = app.user(&admin, "alice", json!({})).await;
    let (bob, _) = app.user(&admin, "bob", json!({})).await;
    let room = alice.create_room("Movie night").await;

    // YouTube media whose oEmbed lookup failed, stored before the room is first loaded
    // (no network needed).
    let db = sameframe_server::db::connect(&app.data.join("sameframe.db"))
        .await
        .unwrap();
    let playback = json!({
        "media": {
            "id": "yt1", "source": "youtube", "kind": "video",
            "url": "https://www.youtube.com/watch?v=dQw4w9WgXcQ", "ref": "dQw4w9WgXcQ",
            "title": "YouTube video",
            "thumbnail": "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg",
            "duration": null,
            "addedBy": { "id": alice_id, "name": "alice", "avatarColor": "#ffffff" },
            "addedAt": 1
        },
        "playing": false, "position": 12.0, "rate": 1.0, "at": 1, "seq": 7
    });
    sameframe_server::db::rooms::save_playback(&db, &room, &playback.to_string(), now_ms())
        .await
        .unwrap();

    let (mut a, hello) = alice.ws(&room).await;
    assert_eq!(hello["playback"]["media"]["title"], "YouTube video");
    let (mut b, _) = bob.ws(&room).await;
    let seq = hello["playback"]["seq"].as_u64().unwrap();

    // Neither field → bad_request.
    b.send(json!({ "t": "meta", "id": 1, "mediaId": "yt1" }))
        .await;
    let err = b.recv_t("error").await;
    assert_eq!(err["code"], "bad_request");

    b.send(json!({ "t": "meta", "mediaId": "yt1", "title": " Never Gonna\nGive You Up " }))
        .await;
    for ws in [&mut a, &mut b] {
        let m = ws.recv_t("playback").await;
        assert_eq!(m["cause"], "media");
        assert_eq!(m["by"], Value::Null);
        assert_eq!(m["playback"]["seq"], seq + 1);
        assert_eq!(m["playback"]["position"], 12.0);
        assert_eq!(m["playback"]["media"]["id"], "yt1");
        assert_eq!(m["playback"]["media"]["title"], "Never Gonna Give You Up");
    }
    let (_, info) = alice.get(&format!("/api/rooms/{room}")).await;
    assert_eq!(
        info["room"]["nowPlaying"]["title"],
        "Never Gonna Give You Up"
    );

    // First report wins: a second title is ignored without an error or broadcast.
    a.send(json!({ "t": "meta", "mediaId": "yt1", "title": "Other" }))
        .await;
    let seen = a.barrier(2).await;
    assert!(find(&seen, "playback").is_none(), "{seen:?}");
    assert!(find(&seen, "error").is_none(), "{seen:?}");

    // Everyone leaves: the title is in the persisted snapshot.
    drop((a, b));
    let mut stored = String::new();
    for _ in 0..50 {
        let row = sameframe_server::db::rooms::get(&db, &room)
            .await
            .unwrap()
            .unwrap();
        stored = row.playback_snapshot().unwrap().media.unwrap().title;
        if stored != "YouTube video" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(stored, "Never Gonna Give You Up");
}

// ------------------------------------------------------------------ abuse limits

/// Sends `rtc.join` and returns the new peer id.
async fn call_join(ws: &mut common::Ws) -> String {
    ws.send(json!({ "t": "rtc.join", "audio": true, "video": false }))
        .await;
    ws.recv_t("rtc.joined").await["self"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn rate_limited(seen: &[Value]) -> usize {
    seen.iter()
        .filter(|m| m["t"] == "error" && m["code"] == "rate_limited")
        .count()
}

#[tokio::test]
async fn call_control_floods_are_rate_limited() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (bob, _) = app.user(&admin, "bob", json!({})).await;
    let (carol, _) = app.user(&admin, "carol", json!({})).await;
    let room = admin.create_room("Room").await;
    let (mut a, _) = admin.ws(&room).await;
    let (mut b, _) = bob.ws(&room).await;
    let (mut c, _) = carol.ws(&room).await;
    let (mut watcher, _) = admin.ws(&room).await;

    // --- an ordinary join → toggle → leave → join is never limited
    c.send(json!({ "t": "rtc.join", "audio": true, "video": false }))
        .await;
    c.send(json!({ "t": "rtc.state", "audio": true, "video": true }))
        .await;
    c.send(json!({ "t": "rtc.leave" })).await;
    c.send(json!({ "t": "rtc.join", "audio": true, "video": false }))
        .await;
    let seen = c.barrier(1).await;
    assert!(find(&seen, "error").is_none(), "{seen:?}");
    assert_eq!(
        seen.iter().filter(|m| m["t"] == "rtc.joined").count(),
        2,
        "{seen:?}"
    );
    watcher.barrier(10).await;

    // --- a re-join loop: six joins pass, then rate_limited (the user cool-down, then the
    // per-connection window), and the session in place stays
    for i in 0..12 {
        a.send(json!({ "t": "rtc.join", "audio": true, "video": false, "id": 100 + i }))
            .await;
    }
    let seen = a.barrier(2).await;
    let joined: Vec<&Value> = seen.iter().filter(|m| m["t"] == "rtc.joined").collect();
    assert_eq!(joined.len(), 6, "{seen:?}");
    assert_eq!(rate_limited(&seen), 6, "{seen:?}");
    let last = joined[5]["self"].clone();
    let seen = watcher.barrier(3).await;
    assert_eq!(
        seen.iter().filter(|m| m["t"] == "rtc.peer.gone").count(),
        5,
        "{seen:?}"
    );
    let (_, hello) = admin.ws(&room).await;
    assert!(
        hello["call"]["peers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["peerId"] == last),
        "{hello:?}"
    );

    // --- an rtc.state toggle loop: ten call commands per 5 s per connection
    call_join(&mut b).await;
    for i in 0..12 {
        let on = i % 2 == 0;
        b.send(json!({ "t": "rtc.state", "audio": true, "video": on, "id": 200 + i }))
            .await;
    }
    let seen = b.barrier(4).await;
    assert_eq!(rate_limited(&seen), 3, "{seen:?}");
    let refused: Vec<&Value> = seen.iter().filter(|m| m["t"] == "error").collect();
    assert_eq!(refused[0]["re"], 209, "{seen:?}");
    // The room heard only the accepted ones (join + 9 toggles).
    let seen = watcher.barrier(5).await;
    assert_eq!(
        seen.iter().filter(|m| m["t"] == "rtc.peer").count(),
        10,
        "{seen:?}"
    );
    // rtc.leave shares the window; the connection itself stays usable.
    b.send(json!({ "t": "rtc.leave", "id": 300 })).await;
    let err = b.recv_t("error").await;
    assert_eq!(
        (err["code"].as_str(), err["re"].as_u64()),
        (Some("rate_limited"), Some(300))
    );
    b.send(json!({ "t": "ping", "c": 1 })).await;
    b.recv_t("pong").await;
}

#[tokio::test]
async fn full_call_join_burst_is_not_limited() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let room = admin.create_room("Room").await;
    // Seven people already in an 8-seat call.
    let mut peers = Vec::new();
    for n in 0..7 {
        let (u, _) = app.user(&admin, &format!("user{n}"), json!({})).await;
        let (mut ws, hello) = u.ws(&room).await;
        if n == 0 {
            assert_eq!(hello["call"]["max"], 8);
        }
        let id = call_join(&mut ws).await;
        peers.push((ws, id));
    }
    // The eighth offers to each of them at once: a ~6 KB offer and 20 candidates apiece.
    let (mut a, _) = admin.ws(&room).await;
    let pa = call_join(&mut a).await;
    let sdp = format!(
        "v=0\r\n{}",
        "a=candidate:1 1 udp 2122260223 10.0.0.1 5000 typ host\r\n".repeat(110)
    );
    assert!(sdp.len() > 6_000);
    let mut n = 0;
    for (_, to) in &peers {
        let offer = json!({ "description": { "sdp": sdp, "type": "offer" } });
        a.send(json!({ "t": "rtc.signal", "to": to, "data": offer, "id": n }))
            .await;
        n += 1;
        for i in 0..20 {
            let cand = json!({ "candidate": { "candidate": format!("candidate:{i} 1 udp 2122260223 192.168.1.{i} 5{i:03} typ host"), "sdpMid": "0", "sdpMLineIndex": 0 } });
            a.send(json!({ "t": "rtc.signal", "to": to, "data": cand, "id": n }))
                .await;
            n += 1;
        }
    }
    let seen = a.barrier(10_000).await;
    assert!(find(&seen, "error").is_none(), "{seen:?}");
    for (ws, _) in &mut peers {
        let m = ws.recv_t("rtc.signal").await;
        assert_eq!(
            (
                m["from"].as_str(),
                m["data"]["description"]["type"].as_str()
            ),
            (Some(pa.as_str()), Some("offer"))
        );
        for i in 0..20 {
            let m = ws.recv_t("rtc.signal").await;
            let text = m["data"]["candidate"]["candidate"].as_str().unwrap();
            assert!(text.starts_with(&format!("candidate:{i} ")), "{text}");
        }
    }
}

#[tokio::test]
async fn signalling_byte_budget_cuts_off_a_flood() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (bob, _) = app.user(&admin, "bob", json!({})).await;
    let room = admin.create_room("Room").await;
    let (mut a, _) = admin.ws(&room).await;
    let (mut b, _) = bob.ws(&room).await;
    call_join(&mut a).await;
    let pb = call_join(&mut b).await;

    // ~30 KB each, well under the 32 KB per-message cap: 17 fit into 512 KiB per 10 s.
    let big = |i: u64| json!({ "description": { "sdp": format!("{i:02}{}", "x".repeat(30_000)), "type": "offer" } });
    let budget = sameframe_server::room::ws::signal_byte_limit(8) as usize;
    assert_eq!(budget, 512 * 1024);
    let size = serde_json::to_string(&big(0)).unwrap().len();
    let fit = budget / size;
    assert_eq!(fit, 17);
    for i in 0..20 {
        a.send(json!({ "t": "rtc.signal", "to": pb, "data": big(i), "id": i }))
            .await;
    }
    // Once cut off, even a tiny candidate is refused until the window ends.
    let small = json!({ "candidate": { "candidate": "candidate:1 1 udp 1 1.2.3.4 9 typ host" } });
    a.send(json!({ "t": "rtc.signal", "to": pb, "data": small, "id": 99 }))
        .await;
    let seen = a.barrier(1000).await;
    let refused: Vec<u64> = seen
        .iter()
        .filter(|m| m["t"] == "error")
        .map(|m| {
            assert_eq!(m["code"], "rate_limited");
            m["re"].as_u64().unwrap()
        })
        .collect();
    assert_eq!(refused, [17, 18, 19, 99]);

    // The target got exactly what fitted, in order, and nothing after the cut.
    let seen = b.barrier(1).await;
    let got: Vec<String> = seen
        .iter()
        .filter(|m| m["t"] == "rtc.signal")
        .map(|m| m["data"]["description"]["sdp"].as_str().unwrap()[..2].to_owned())
        .collect();
    let want: Vec<String> = (0..fit).map(|i| format!("{i:02}")).collect();
    assert_eq!(got, want);
}

#[tokio::test]
async fn player_title_needs_control_or_queue_and_is_cleaned() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (alice, alice_id) = app.user(&admin, "alice", json!({})).await;
    let (bob, bob_id) = app.user(&admin, "bob", json!({})).await;
    let room = alice.create_room("Movie night").await;
    let db = sameframe_server::db::connect(&app.data.join("sameframe.db"))
        .await
        .unwrap();
    let playback = json!({
        "media": {
            "id": "yt1", "source": "youtube", "kind": "video",
            "url": "https://www.youtube.com/watch?v=dQw4w9WgXcQ", "ref": "dQw4w9WgXcQ",
            "title": "YouTube video",
            "thumbnail": "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg",
            "duration": null,
            "addedBy": { "id": alice_id, "name": "alice", "avatarColor": "#ffffff" },
            "addedAt": 1
        },
        "playing": false, "position": 0.0, "rate": 1.0, "at": 1, "seq": 1
    });
    sameframe_server::db::rooms::save_playback(&db, &room, &playback.to_string(), now_ms())
        .await
        .unwrap();

    let (mut a, _) = alice.ws(&room).await;
    let (mut b, _) = bob.ws(&room).await;
    a.send(json!({ "t": "member.perms", "userId": bob_id, "overrides": { "control": false, "queue": false } }))
        .await;
    let me = b.recv_t("self").await;
    assert_eq!(
        (
            me["self"]["perms"]["control"].as_bool(),
            me["self"]["perms"]["queue"].as_bool()
        ),
        (Some(false), Some(false))
    );

    // Bob may not name the media: silently ignored.
    b.send(json!({ "t": "meta", "mediaId": "yt1", "title": "Totally the real title" }))
        .await;
    let seen = b.barrier(1).await;
    assert!(find(&seen, "playback").is_none(), "{seen:?}");
    assert!(find(&seen, "error").is_none(), "{seen:?}");

    // Only invisible characters from the owner: empty after cleaning, ignored.
    a.send(json!({ "t": "meta", "mediaId": "yt1", "title": "\u{202E}\u{200B} \u{FEFF}\u{2066}\u{00AD}" }))
        .await;
    let seen = a.barrier(2).await;
    assert!(find(&seen, "playback").is_none(), "{seen:?}");
    assert!(find(&seen, "error").is_none(), "{seen:?}");

    // The owner's real title is accepted, with bidi and zero-width characters dropped.
    a.send(json!({ "t": "meta", "mediaId": "yt1", "title": "Ne\u{200B}ver \u{202E}Gonna\u{202C}\u{200F}" }))
        .await;
    for ws in [&mut a, &mut b] {
        let m = ws.recv_t("playback").await;
        assert_eq!(m["playback"]["media"]["title"], "Never Gonna");
    }
}
