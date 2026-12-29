//! Production edition, part 2b (PRODUCTION.md §5.3, §6): demo rooms, and the corrections to the
//! earlier parts — ownership transfer, the atomic room count, password-check limits and
//! the room list's thumbnails.

mod common;

use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use common::{Client, TestApp};
use reqwest::header::SET_COOKIE;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

const HOUR_MS: i64 = 60 * 60 * 1000;
const FILM: &str = "https://example.com/film.mp4";

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

async fn production() -> TestApp {
    common::spawn_with_env(&[("SAMEFRAME_MODE", "production")]).await
}

async fn signup(app: &TestApp, username: &str) -> (Client, String) {
    let mut c = app.client();
    let body = json!({ "username": username, "email": format!("{username}@example.com"),
                       "password": "password-123" });
    let (s, v, h) = c.send(Method::POST, "/api/auth/signup", Some(body)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let cookie = h[SET_COOKIE].to_str().unwrap();
    c.cookie = Some(cookie.split(';').next().unwrap().to_owned());
    (c, v["user"]["id"].as_str().unwrap().to_owned())
}

async fn plan(admin: &Client, name: &str, extra: Value) -> String {
    let mut body = json!({ "name": name, "priceMinor": 500, "currency": "USD",
        "periodDays": 30, "storageMb": 1024, "maxViewers": 4, "maxRooms": 3,
        "downloads": true, "calls": true, "publicLinks": false });
    body.as_object_mut()
        .unwrap()
        .extend(extra.as_object().cloned().unwrap_or_default());
    let (s, v) = admin.post("/api/admin/plans", body).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    v["plan"]["id"].as_str().unwrap().to_owned()
}

async fn grant(admin: &Client, uid: &str, plan_id: &str) {
    let (s, v) = admin
        .post(
            &format!("/api/admin/users/{uid}/subscription"),
            json!({ "planId": plan_id }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
}

async fn open_db(app: &TestApp) -> sqlx::SqlitePool {
    let opts = SqliteConnectOptions::from_str("sqlite://")
        .unwrap()
        .filename(app.data.join("sameframe.db"))
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5));
    SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(opts)
        .await
        .unwrap()
}

async fn add_file(app: &TestApp, db: &sqlx::SqlitePool, owner: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = format!("fd{:x}{}", now_ms(), NEXT.fetch_add(1, Ordering::Relaxed));
    let rel = format!("media/{}/{id}.mp4", &id[..2]);
    let blob = app.data.join(&rel);
    std::fs::create_dir_all(blob.parent().unwrap()).unwrap();
    std::fs::write(&blob, vec![7u8; 100]).unwrap();
    let thumb = app
        .data
        .join("thumbs")
        .join(&id[..2])
        .join(format!("{id}.webp"));
    std::fs::create_dir_all(thumb.parent().unwrap()).unwrap();
    std::fs::write(&thumb, b"RIFF....WEBP").unwrap();
    sqlx::query(
        "INSERT INTO files (id, folder_id, name, storage_path, size, mime, kind, status,
             thumb_at, owner_id, source, created_at)
         VALUES (?, NULL, ?, ?, 100, 'video/mp4', 'video', 'ready', 1, ?, 'upload', ?)",
    )
    .bind(&id)
    .bind(format!("film-{id}.mp4"))
    .bind(&rel)
    .bind(owner)
    .bind(now_ms())
    .execute(db)
    .await
    .unwrap();
    id
}

async fn range_status(c: &Client, path: &str) -> StatusCode {
    c.raw(Method::GET, path, &[("range", "bytes=0-1")], None)
        .await
        .0
}

async fn set_demo(admin: &Client, demo: Value) {
    let (s, v) = admin
        .patch("/api/admin/site", json!({ "demo": demo }))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
}

async fn open_demo(c: &Client) -> String {
    let (s, v) = c.post("/api/demo", json!({})).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v["roomId"].as_str().unwrap().to_owned()
}

fn find<'a>(seen: &'a [Value], t: &str) -> Option<&'a Value> {
    seen.iter().find(|m| m["t"] == t)
}

// ----------------------------------------------------------------------- demo rooms

#[tokio::test]
async fn no_demo_no_demo_room() {
    let app = production().await;
    let admin = app.admin().await;
    let (sam, _) = signup(&app, "sam").await;
    let (s, _) = sam.post("/api/demo", json!({})).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // Set but not enabled.
    set_demo(&admin, json!({ "media": { "kind": "url", "url": FILM } })).await;
    let (s, _) = sam.post("/api/demo", json!({})).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // Private mode has none.
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (s, _) = admin.post("/api/demo", json!({})).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_demo_room_with_a_link() {
    let app = production().await;
    let admin = app.admin().await;
    set_demo(
        &admin,
        json!({ "enabled": true, "media": { "kind": "url", "url": FILM }, "seats": 2 }),
    )
    .await;
    // Without a plan: one demo room per user.
    let (sam, sam_id) = signup(&app, "sam").await;
    let room = open_demo(&sam).await;
    assert_eq!(open_demo(&sam).await, room);
    let path = format!("/api/rooms/{room}");
    let (_, v) = sam.get(&path).await;
    let r = &v["room"];
    assert_eq!(r["demo"], true);
    assert_eq!(r["name"], "Demo room");
    assert_eq!(r["ownerId"], sam_id);
    assert_eq!(r["capacity"], 2);
    assert_eq!(r["suspended"], false);
    assert_eq!(r["calls"], false);
    assert_eq!(r["guestLink"], Value::Null);
    let (_, a) = sam.get("/api/account").await;
    assert_eq!(a["usage"]["rooms"], 0);

    let (mut ws, hello) = sam.ws(&room).await;
    let pb = &hello["playback"];
    assert_eq!(pb["media"]["url"], FILM);
    assert_eq!(
        (&pb["playing"], &pb["position"]),
        (&json!(false), &json!(0.0))
    );
    assert_eq!(hello["self"]["role"], "owner");
    assert_eq!(hello["self"]["perms"]["queue"], false);
    assert_eq!(hello["self"]["perms"]["call"], false);
    assert_eq!(hello["self"]["perms"]["control"], true);

    // Locked for the owner too.
    let refused = [
        json!({ "t": "queue.add", "url": "https://example.com/b.mp4" }),
        json!({ "t": "queue.clear" }),
        json!({ "t": "queue.next" }),
        json!({ "t": "stop" }),
        json!({ "t": "room.update", "name": "Mine" }),
        json!({ "t": "room.update", "settings": { "guestAccess": true } }),
        json!({ "t": "rtc.join", "audio": true, "video": false }),
    ];
    for (i, cmd) in refused.into_iter().enumerate() {
        let mut cmd = cmd;
        cmd["id"] = json!(100 + i);
        ws.send(cmd.clone()).await;
        let e = ws.recv_t("error").await;
        assert_eq!(e["re"], 100 + i, "{cmd}");
        assert_eq!(e["code"], "forbidden", "{cmd}: {e}");
    }
    // Playing works.
    ws.send(json!({ "t": "play", "position": 0.0, "seq": pb["seq"] }))
        .await;
    let p = ws.recv_t("playback").await;
    assert_eq!(p["playback"]["playing"], true);
    ws.send(json!({ "t": "chat", "text": "hello" })).await;
    ws.recv_t("chat").await;

    // REST refuses the name, the public link and its reset.
    let (s, _) = sam.patch(&path, json!({ "name": "Mine" })).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = sam
        .patch(&path, json!({ "settings": { "guestAccess": true } }))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = sam
        .post(&format!("{path}/guest-link/reset"), json!({}))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Seats from the settings; a friend may come, nobody can be given the room.
    let (bob, bob_id) = signup(&app, "bob").await;
    let (_b_ws, _) = bob.ws(&room).await;
    let (carol, _) = signup(&app, "carol").await;
    assert_eq!(carol.ws_refused(&room, true).await, 403);
    ws.send(json!({ "t": "room.transfer", "userId": bob_id, "id": 7 }))
        .await;
    let e = ws.recv_t("error").await;
    assert_eq!(
        (e["re"].as_i64(), e["code"].as_str()),
        (Some(7), Some("forbidden"))
    );

    // Not counted towards maxRooms: a one-room plan still makes its room.
    let p = plan(&admin, "Solo", json!({ "maxRooms": 1 })).await;
    grant(&admin, &sam_id, &p).await;
    sam.create_room("Mine").await;

    // A day later the hourly task deletes it; the next request makes a fresh one.
    sameframe_server::housekeeping::hourly(&app.state, now_ms() + 25 * HOUR_MS).await;
    let (seen, _) = ws.closed().await;
    assert_eq!(find(&seen, "kicked").unwrap()["reason"], "room_deleted");
    assert_eq!(sam.get(&path).await.0, StatusCode::NOT_FOUND);
    let fresh = open_demo(&sam).await;
    assert_ne!(fresh, room);

    // A changed medium deletes the demo rooms too.
    let (mut ws, _) = sam.ws(&fresh).await;
    set_demo(
        &admin,
        json!({ "media": { "kind": "url", "url": "https://example.com/other.mp4" } }),
    )
    .await;
    let (seen, _) = ws.closed().await;
    assert_eq!(find(&seen, "kicked").unwrap()["reason"], "room_deleted");
    let newer = open_demo(&sam).await;
    let (_, hello) = sam.ws(&newer).await;
    assert_eq!(
        hello["playback"]["media"]["url"],
        "https://example.com/other.mp4"
    );
    // Switched off: gone, and no more.
    set_demo(&admin, json!({ "enabled": false })).await;
    assert_eq!(
        sam.get(&format!("/api/rooms/{newer}")).await.0,
        StatusCode::NOT_FOUND
    );
    let (s, _) = sam.post("/api/demo", json!({})).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // Unrelated edits keep demo rooms.
    set_demo(&admin, json!({ "enabled": true })).await;
    let room = open_demo(&sam).await;
    let (s, _) = admin
        .patch("/api/admin/site", json!({ "siteName": "Cinema" }))
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        sam.get(&format!("/api/rooms/{room}")).await.0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn a_demo_room_with_a_library_file() {
    let app = production().await;
    let admin = app.admin().await;
    let admin_id = admin.get("/api/auth/me").await.1["user"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let db = open_db(&app).await;
    let film = add_file(&app, &db, &admin_id).await;
    set_demo(
        &admin,
        json!({ "enabled": true, "media": { "kind": "file", "fileId": film } }),
    )
    .await;
    let (sam, _) = signup(&app, "sam").await;
    let (bob, _) = signup(&app, "bob").await;
    let room = open_demo(&sam).await;
    let stream = format!("/api/files/{film}/stream");
    assert_eq!(range_status(&sam, &stream).await, StatusCode::NOT_FOUND);

    let (_ws, hello) = sam.ws(&room).await;
    assert_eq!(hello["playback"]["media"]["ref"], film);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while range_status(&sam, &stream).await != StatusCode::PARTIAL_CONTENT {
        assert!(tokio::time::Instant::now() < deadline, "never served");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    // Never as an attachment, and not for someone outside the room.
    let (s, _) = sam.get(&format!("/api/files/{film}/download")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(range_status(&bob, &stream).await, StatusCode::NOT_FOUND);
    // The admin's thumbnail is not offered in the room list to a visitor.
    let (_, v) = sam.get(&format!("/api/rooms/{room}")).await;
    assert_eq!(v["room"]["nowPlaying"]["thumbnail"], Value::Null);
    let (_, v) = admin.get(&format!("/api/rooms/{room}")).await;
    assert!(v["room"]["nowPlaying"]["thumbnail"].is_string());
}

// ----------------------------------------------------------------------- corrections

#[tokio::test]
async fn ownership_goes_only_to_a_plan_with_room_for_it() {
    let app = production().await;
    let admin = app.admin().await;
    let solo = plan(&admin, "Solo", json!({ "maxRooms": 1 })).await;
    let trio = plan(&admin, "Trio", json!({})).await;
    let (alice, a_id) = signup(&app, "alice").await;
    let (bob, b_id) = signup(&app, "bob").await;
    grant(&admin, &a_id, &trio).await;
    let room = alice.create_room("Night").await;
    let (mut a_ws, _) = alice.ws(&room).await;
    let (_b_ws, _) = bob.ws(&room).await;
    let transfer = json!({ "t": "room.transfer", "userId": b_id, "id": 1 });

    // No plan.
    a_ws.send(transfer.clone()).await;
    let e = a_ws.recv_t("error").await;
    assert_eq!(
        (e["re"].as_i64(), e["code"].as_str()),
        (Some(1), Some("forbidden"))
    );
    assert!(e["message"].as_str().unwrap().contains("plan"), "{e}");
    // A plan that is full.
    grant(&admin, &b_id, &solo).await;
    bob.create_room("His").await;
    a_ws.send(transfer.clone()).await;
    let e = a_ws.recv_t("error").await;
    assert_eq!(e["re"], 1);
    // Room for one more.
    grant(&admin, &b_id, &trio).await;
    a_ws.send(transfer).await;
    let r = a_ws.recv_t("room").await;
    assert_eq!(r["room"]["ownerId"], b_id);
}

#[tokio::test]
async fn the_room_count_is_checked_with_the_insert() {
    let app = production().await;
    let admin = app.admin().await;
    let solo = plan(&admin, "Solo", json!({ "maxRooms": 2 })).await;
    let (alice, a_id) = signup(&app, "alice").await;
    grant(&admin, &a_id, &solo).await;
    let attempts = (0..8).map(|i| {
        let alice = &alice;
        async move {
            alice
                .post("/api/rooms", json!({ "name": format!("R{i}") }))
                .await
                .0
        }
    });
    let results = futures_util::future::join_all(attempts).await;
    let created = results
        .iter()
        .filter(|s| **s == StatusCode::CREATED)
        .count();
    assert_eq!(created, 2, "{results:?}");
    assert!(
        results
            .iter()
            .all(|s| *s == StatusCode::CREATED || *s == StatusCode::FORBIDDEN)
    );
    // Private mode keeps 403 forbidden for what is not allowed.
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (sam, _) = app
        .user(&admin, "sam", json!({ "canCreateRooms": false }))
        .await;
    let (s, v) = sam.post("/api/rooms", json!({ "name": "R" })).await;
    assert_eq!(
        (s, v["error"]["code"].as_str()),
        (StatusCode::FORBIDDEN, Some("forbidden"))
    );
    let (s, _) = sam
        .post("/api/uploads", json!({ "name": "a.mp4", "size": 10 }))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn wrong_passwords_are_rate_limited() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (sam, _) = app.user(&admin, "sam", json!({})).await;
    for _ in 0..10 {
        let (s, v) = sam
            .patch(
                "/api/auth/me",
                json!({ "email": "sam@example.com", "password": "wrong-one" }),
            )
            .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
        assert_eq!(v["error"]["code"], "wrong_password");
    }
    // Now even the right password waits, on every endpoint that checks it.
    let (s, _) = sam
        .patch(
            "/api/auth/me",
            json!({ "email": "sam@example.com", "password": "password-123" }),
        )
        .await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
    let (s, _) = sam
        .post(
            "/api/auth/password",
            json!({ "current": "password-123", "new": "password-456" }),
        )
        .await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
    let (s, _) = sam
        .post("/api/account/delete", json!({ "password": "password-123" }))
        .await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
    // Per user: somebody else is not affected; right passwords never count.
    let (bob, _) = app.user(&admin, "bob", json!({})).await;
    for _ in 0..12 {
        let (s, _) = bob
            .patch(
                "/api/auth/me",
                json!({ "email": "bob@example.com", "password": "password-123" }),
            )
            .await;
        assert_eq!(s, StatusCode::OK);
    }
}

#[tokio::test]
async fn room_list_thumbnails_follow_the_byte_rule() {
    let app = production().await;
    let admin = app.admin().await;
    let p = plan(&admin, "Plus", json!({})).await;
    let (alice, a_id) = signup(&app, "alice").await;
    let (carol, c_id) = signup(&app, "carol").await;
    grant(&admin, &a_id, &p).await;
    grant(&admin, &c_id, &p).await;
    let db = open_db(&app).await;
    let film = add_file(&app, &db, &a_id).await;
    let room = alice.create_room("Night").await;
    let (mut ws, _) = alice.ws(&room).await;
    ws.send(json!({ "t": "queue.add", "fileId": film })).await;
    ws.recv_t("playback").await;
    let (_c_ws, _) = carol.ws(&room).await;

    let thumb = |v: &Value| v["room"]["nowPlaying"]["thumbnail"].clone();
    let path = format!("/api/rooms/{room}");
    assert!(thumb(&alice.get(&path).await.1).is_string());
    assert!(thumb(&admin.get(&path).await.1).is_string());
    assert_eq!(thumb(&carol.get(&path).await.1), Value::Null);
    // The same in the lists.
    let v = common::wait_json(&carol, "/api/rooms", Duration::from_secs(5), |v| {
        v["recent"].as_array().is_some_and(|r| !r.is_empty())
    })
    .await;
    let recent = v["recent"].as_array().unwrap();
    let r = recent.iter().find(|r| r["id"] == room.as_str()).unwrap();
    assert_eq!(r["nowPlaying"]["thumbnail"], Value::Null);
    assert!(r["nowPlaying"]["title"].is_string());
    let (_, v) = alice.get("/api/rooms").await;
    assert!(v["mine"][0]["nowPlaying"]["thumbnail"].is_string());
}
