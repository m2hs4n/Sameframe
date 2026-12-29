//! REST integration tests against an in-process server.

mod common;

use reqwest::header::{CONTENT_SECURITY_POLICY, SET_COOKIE, X_CONTENT_TYPE_OPTIONS};
use reqwest::{Method, StatusCode};
use serde_json::json;

#[tokio::test]
async fn health_errors_and_headers() {
    let app = common::spawn().await;
    let c = app.client();
    let (s, v, h) = c.send(Method::GET, "/api/health", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["status"], "ok");
    assert!(v["version"].is_string());
    assert!(h.get(CONTENT_SECURITY_POLICY).is_some());
    assert_eq!(h.get(X_CONTENT_TYPE_OPTIONS).unwrap(), "nosniff");
    // Calls need the camera and microphone on our own origin; nothing else is granted.
    assert_eq!(
        h.get("permissions-policy").unwrap(),
        "camera=(self), microphone=(self), display-capture=(), geolocation=()"
    );
    assert!(h.get("feature-policy").is_none());

    let (s, v) = c.get("/api/does-not-exist").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(v["error"]["code"], "not_found");

    let (s, v) = c.get("/api/auth/me").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert_eq!(v["error"]["code"], "unauthorized");

    // No web build in tests: non-API paths are a plain 404, the API still works.
    let (s, _) = c.get("/some/page").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn login_me_logout() {
    let app = common::spawn().await;
    let mut c = app.client();
    let (s, v) = c.try_login("admin", "wrong-password").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert_eq!(v["error"]["code"], "unauthorized");

    let (s, v, h) = c
        .send(
            Method::POST,
            "/api/auth/login",
            Some(json!({ "username": "ADMIN", "password": common::ADMIN_PASSWORD })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "usernames are case-insensitive: {v}");
    let cookie = h.get(SET_COOKIE).unwrap().to_str().unwrap();
    assert!(cookie.starts_with("sameframe_session="));
    assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Lax"));
    assert!(!cookie.contains("Secure"));
    assert_eq!(v["user"]["role"], "admin");
    assert_eq!(v["user"]["canUpload"], true);
    assert!(v["user"].get("passwordHash").is_none());
    c.cookie = Some(cookie.split(';').next().unwrap().to_owned());

    let (s, v) = c.get("/api/auth/me").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["user"]["username"], "admin");

    let (s, v) = c
        .patch(
            "/api/auth/me",
            json!({ "displayName": " The Admin ", "avatarColor": "#AABBCC" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["user"]["displayName"], "The Admin");
    assert_eq!(v["user"]["avatarColor"], "#aabbcc");
    let (s, _) = c
        .patch("/api/auth/me", json!({ "avatarColor": "red" }))
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // State-changing requests need a matching Origin.
    let res = c
        .http
        .post(format!("{}/api/auth/logout", c.base))
        .header("cookie", c.cookie.clone().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    let res = c
        .http
        .post(format!("{}/api/auth/logout", c.base))
        .header("cookie", c.cookie.clone().unwrap())
        .header("origin", "http://evil.example")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    let (s, _, h) = c.send(Method::POST, "/api/auth/logout", None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert!(
        h.get(SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .contains("Max-Age=0")
    );
    let (s, _) = c.get("/api/auth/me").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn login_rate_limit() {
    let app = common::spawn().await;
    let mut c = app.client();
    for _ in 0..10 {
        let (s, _) = c.try_login("admin", "nope-nope").await;
        assert_eq!(s, StatusCode::UNAUTHORIZED);
    }
    let (s, v) = c.try_login("admin", common::ADMIN_PASSWORD).await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(v["error"]["code"], "rate_limited");
    // Other usernames from the same IP are unaffected.
    let (s, _) = c.try_login("someone", "nope-nope").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn login_limit_holds_under_a_concurrent_burst() {
    let app = common::spawn().await;
    let burst = (0..25).map(|_| {
        let mut c = app.client();
        async move { c.try_login("admin", "nope-nope").await.0 }
    });
    let statuses = futures_util::future::join_all(burst).await;
    let count = |want| statuses.iter().filter(|s| **s == want).count();
    assert_eq!(count(StatusCode::UNAUTHORIZED), 10, "{statuses:?}");
    assert_eq!(count(StatusCode::TOO_MANY_REQUESTS), 15, "{statuses:?}");
}

#[tokio::test]
async fn login_spraying_is_limited_per_ip() {
    let app = common::spawn().await;
    let mut c = app.client();
    // Invalid usernames are refused like wrong passwords, without counting.
    for bad in ["x", "has space", &"y".repeat(5000)] {
        let (s, v) = c.try_login(bad, "nope-nope").await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{bad}");
        assert_eq!(v["error"]["message"], "Wrong username or password.");
    }
    // 30 failures across 30 usernames, then this client is slowed down for any name…
    for i in 0..30 {
        let (s, _) = c.try_login(&format!("user{i}"), "nope-nope").await;
        assert_eq!(s, StatusCode::UNAUTHORIZED);
    }
    let (s, _) = c.try_login("admin", common::ADMIN_PASSWORD).await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
    // …while the account itself is not locked: the per-username window is per client,
    // so another address could still sign in (covered by the limiter's unit tests).

    // Oversized bodies are refused before they are parsed.
    let big = json!({ "username": "admin", "password": "p".repeat(10_000) });
    let (s, v) = c.post("/api/auth/login", big).await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(v["error"]["code"], "too_large");
}

#[tokio::test]
async fn change_password_revokes_other_sessions() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (alice, _) = app.user(&admin, "alice", json!({})).await;
    let mut alice2 = app.client();
    alice2.login("alice", "password-123").await;

    let (s, b) = alice
        .post(
            "/api/auth/password",
            json!({ "current": "bad", "new": "new-password-1" }),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(b["error"]["code"], "wrong_password");
    let (s, b) = alice
        .post(
            "/api/auth/password",
            json!({ "current": "password-123", "new": "" }),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(b["error"]["code"], "bad_request");
    let (s, _) = alice
        .post(
            "/api/auth/password",
            json!({ "current": "password-123", "new": "new-password-1" }),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(alice.get("/api/auth/me").await.0, StatusCode::OK);
    assert_eq!(alice2.get("/api/auth/me").await.0, StatusCode::UNAUTHORIZED);
    let mut again = app.client();
    again.login("alice", "new-password-1").await;
}

#[tokio::test]
async fn admin_user_management() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (me, _) = admin.get("/api/auth/me").await;
    assert_eq!(me, StatusCode::OK);
    let admin_id = admin.get("/api/auth/me").await.1["user"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Defaults: canCreateRooms true, the rest false.
    let (s, v) = admin
        .post(
            "/api/admin/users",
            json!({ "username": "bob", "password": "password-123" }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED);
    let bob_id = v["user"]["id"].as_str().unwrap().to_owned();
    assert_eq!(v["user"]["role"], "user");
    assert_eq!(v["user"]["displayName"], "bob");
    assert_eq!(v["user"]["canCreateRooms"], true);
    assert_eq!(v["user"]["canUpload"], false);
    assert_eq!(v["user"]["disabled"], false);

    let (s, _) = admin
        .post(
            "/api/admin/users",
            json!({ "username": "BOB", "password": "password-123" }),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    for bad in [
        json!({ "username": "b", "password": "password-123" }),
        json!({ "username": "bad name", "password": "password-123" }),
        json!({ "username": "carol", "password": "" }),
        json!({ "username": "carol", "password": "password-123", "role": "root" }),
    ] {
        let (s, _) = admin.post("/api/admin/users", bad).await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
    }

    let mut bob = app.client();
    bob.login("bob", "password-123").await;
    assert_eq!(bob.get("/api/admin/users").await.0, StatusCode::FORBIDDEN);
    assert_eq!(bob.get("/api/admin/stats").await.0, StatusCode::FORBIDDEN);

    let (s, v) = admin.get("/api/admin/users").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["users"].as_array().unwrap().len(), 2);

    // Self-protection.
    let me_path = format!("/api/admin/users/{admin_id}");
    assert_eq!(
        admin.patch(&me_path, json!({ "role": "user" })).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        admin.patch(&me_path, json!({ "disabled": true })).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(admin.delete(&me_path).await.0, StatusCode::BAD_REQUEST);

    let bob_path = format!("/api/admin/users/{bob_id}");
    let (s, v) = admin
        .patch(
            &bob_path,
            json!({ "canUpload": true, "displayName": "Bobby" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["user"]["canUpload"], true);
    assert_eq!(v["user"]["displayName"], "Bobby");

    // Disabling revokes sessions and blocks sign-in.
    let (s, v) = admin.patch(&bob_path, json!({ "disabled": true })).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["user"]["disabled"], true);
    assert_eq!(bob.get("/api/auth/me").await.0, StatusCode::UNAUTHORIZED);
    let (s, _) = bob.try_login("bob", "password-123").await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    admin.patch(&bob_path, json!({ "disabled": false })).await;

    // Password reset revokes sessions.
    bob.login("bob", "password-123").await;
    let (s, _) = admin
        .patch(&bob_path, json!({ "password": "another-pass-1" }))
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(bob.get("/api/auth/me").await.0, StatusCode::UNAUTHORIZED);
    bob.login("bob", "another-pass-1").await;

    // Promote and demote another admin (two admins exist, so demotion is allowed).
    let (s, v) = admin.patch(&bob_path, json!({ "role": "admin" })).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["user"]["role"], "admin");
    let (s, _) = admin.patch(&bob_path, json!({ "role": "user" })).await;
    assert_eq!(s, StatusCode::OK);

    let (s, v) = admin.get("/api/admin/stats").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["users"], 2);
    assert_eq!(v["rooms"], 0);
    assert!(v["diskTotalBytes"].as_u64().unwrap() > 0);
    assert!(v.get("ffmpegVersion").is_some() && v.get("ytdlpVersion").is_some());

    assert_eq!(admin.delete(&bob_path).await.0, StatusCode::NO_CONTENT);
    assert_eq!(admin.delete(&bob_path).await.0, StatusCode::NOT_FOUND);
    assert_eq!(bob.get("/api/auth/me").await.0, StatusCode::UNAUTHORIZED);
}

/// The admin page polls the stats; the external tools are not started for every poll.
#[tokio::test]
async fn stats_remember_the_tool_versions() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("runs");
    let bin = dir.path().join("tool");
    let script = format!("#!/bin/sh\necho run >> '{}'\necho 1.2.3\n", log.display());
    std::fs::write(&bin, script).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let bin = bin.to_str().unwrap();
    let app =
        common::spawn_with_env(&[("SAMEFRAME_FFMPEG_BIN", bin), ("SAMEFRAME_YTDLP_BIN", bin)])
            .await;
    let admin = app.admin().await;
    for _ in 0..3 {
        let (_, v) = admin.get("/api/admin/stats").await;
        assert_eq!(v["ffmpegVersion"], "1.2.3");
        assert_eq!(v["ytdlpVersion"], "1.2.3");
    }
    let runs = std::fs::read_to_string(&log).unwrap();
    assert_eq!(runs.lines().count(), 2, "one start per tool");
}

#[tokio::test]
async fn invite_and_register() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (s, v) = admin
        .post(
            "/api/admin/invites",
            json!({ "maxUses": 1, "canUpload": true }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let code = v["invite"]["code"].as_str().unwrap().to_owned();
    assert_eq!(v["invite"]["uses"], 0);
    assert_eq!(v["invite"]["canCreateRooms"], true);
    assert_eq!(v["invite"]["canUpload"], true);

    let anon = app.client();
    assert_eq!(
        anon.get(&format!("/api/invites/{code}")).await.1["valid"],
        true
    );
    assert_eq!(anon.get("/api/invites/nope").await.1["valid"], false);

    let (s, _) = anon
        .post(
            "/api/auth/register",
            json!({ "code": "nope", "username": "dana", "password": "password-123" }),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = anon
        .post(
            "/api/auth/register",
            json!({ "code": code, "username": "admin", "password": "password-123" }),
        )
        .await;
    assert_eq!(
        s,
        StatusCode::CONFLICT,
        "taken username does not consume the invite"
    );

    let (s, v, h) = anon
        .send(
            Method::POST,
            "/api/auth/register",
            Some(json!({ "code": code, "username": "dana", "password": "password-123", "displayName": "Dana" })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["user"]["displayName"], "Dana");
    assert_eq!(v["user"]["canUpload"], true);
    assert_eq!(v["user"]["canDownload"], false);
    let mut dana = app.client();
    dana.cookie = Some(
        h.get(SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_owned(),
    );
    assert_eq!(dana.get("/api/auth/me").await.1["user"]["username"], "dana");

    // Used up.
    assert_eq!(
        anon.get(&format!("/api/invites/{code}")).await.1["valid"],
        false
    );
    let (s, _) = anon
        .post(
            "/api/auth/register",
            json!({ "code": code, "username": "erin", "password": "password-123" }),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    let (_, v) = admin.get("/api/admin/invites").await;
    assert_eq!(v["invites"][0]["uses"], 1);
    assert_eq!(
        admin.delete(&format!("/api/admin/invites/{code}")).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        admin.delete(&format!("/api/admin/invites/{code}")).await.0,
        StatusCode::NOT_FOUND
    );
    let (s, _) = admin
        .post("/api/admin/invites", json!({ "maxUses": 0 }))
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rooms_crud_and_permissions() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (alice, alice_id) = app.user(&admin, "alice", json!({})).await;
    let (bob, _) = app
        .user(&admin, "bob", json!({ "canCreateRooms": false }))
        .await;

    assert_eq!(
        bob.post("/api/rooms", json!({ "name": "Nope" })).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        alice.post("/api/rooms", json!({ "name": "  " })).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        alice
            .post("/api/rooms", json!({ "name": "x".repeat(61) }))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );

    let (s, v) = alice
        .post(
            "/api/rooms",
            json!({ "name": " Movie night ", "settings": { "listed": true } }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let room = &v["room"];
    let id = room["id"].as_str().unwrap().to_owned();
    assert_eq!(id.len(), 10);
    assert_eq!(room["name"], "Movie night");
    assert_eq!(room["ownerId"], alice_id);
    assert_eq!(room["owner"]["name"], "alice");
    assert_eq!(room["settings"]["listed"], true);
    assert_eq!(room["settings"]["autoplayNext"], true);
    assert_eq!(room["settings"]["defaultControl"], true);
    assert_eq!(room["settings"]["defaultCall"], true);
    assert_eq!(room["online"], 0);
    assert!(room["nowPlaying"].is_null());
    let private = alice.create_room("Private").await;

    let (_, v) = alice.get("/api/rooms").await;
    assert_eq!(v["mine"].as_array().unwrap().len(), 2);
    assert!(v["listed"].as_array().unwrap().is_empty());
    let (_, v) = bob.get("/api/rooms").await;
    assert!(v["mine"].as_array().unwrap().is_empty());
    assert_eq!(v["listed"][0]["id"], id);
    assert!(v["recent"].as_array().unwrap().is_empty());

    // Visiting an unlisted room puts it in "recent".
    let (ws, _) = bob.ws(&private).await;
    drop(ws);
    let (_, v) = bob.get("/api/rooms").await;
    assert_eq!(v["recent"][0]["id"], private);
    assert_eq!(v["listed"].as_array().unwrap().len(), 1);

    let (s, v) = bob.get(&format!("/api/rooms/{id}")).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["banned"], false);
    assert_eq!(bob.get("/api/rooms/nope").await.0, StatusCode::NOT_FOUND);

    let path = format!("/api/rooms/{id}");
    assert_eq!(
        bob.patch(&path, json!({ "name": "Mine" })).await.0,
        StatusCode::FORBIDDEN
    );
    let (s, v) = alice
        .patch(
            &path,
            json!({ "name": "Renamed", "settings": { "locked": true } }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["room"]["name"], "Renamed");
    assert_eq!(v["room"]["settings"]["locked"], true);
    assert_eq!(v["room"]["settings"]["listed"], true);
    // Admins act as owners.
    let (s, _) = admin
        .patch(&path, json!({ "settings": { "locked": false } }))
        .await;
    assert_eq!(s, StatusCode::OK);

    assert_eq!(bob.delete(&path).await.0, StatusCode::FORBIDDEN);
    assert_eq!(alice.delete(&path).await.0, StatusCode::NO_CONTENT);
    assert_eq!(alice.get(&path).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn media_resolve() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (s, v) = admin
        .post(
            "/api/media/resolve",
            json!({ "url": "https://cdn.example.com/films/My%20Film.mp4" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["embeddable"], true);
    assert_eq!(v["media"]["source"], "direct");
    assert_eq!(v["media"]["kind"], "video");
    assert_eq!(v["media"]["title"], "My Film");
    assert!(v["media"]["ref"].is_null());

    let (_, v) = admin
        .post(
            "/api/media/resolve",
            json!({ "url": "https://cdn.example.com/a/song.flac" }),
        )
        .await;
    assert_eq!(v["media"]["kind"], "audio");
    let (_, v) = admin
        .post(
            "/api/media/resolve",
            json!({ "url": "https://cdn.example.com/live/index.m3u8" }),
        )
        .await;
    assert_eq!(v["media"]["source"], "hls");
    let (_, v) = admin
        .post(
            "/api/media/resolve",
            json!({ "url": "https://some-site.example/watch/123" }),
        )
        .await;
    assert_eq!(v["embeddable"], false);

    let (s, v) = admin
        .post("/api/media/resolve", json!({ "url": "ftp://x/y.mp4" }))
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(v["error"]["code"], "bad_request");
    let (s, _) = admin.post("/api/media/resolve", json!({ "nope": 1 })).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    // Links are capped at 2048 bytes.
    let long = format!("https://x.example/{}.mp4", "a".repeat(2048));
    let (s, v) = admin
        .post("/api/media/resolve", json!({ "url": long }))
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(v["error"]["message"], "That link is too long.");
    assert_eq!(
        app.client()
            .post("/api/media/resolve", json!({ "url": "https://x/a.mp4" }))
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn serves_the_spa() {
    let index =
        b"<!doctype html><html><head><script>window.boot=1</script></head><body></body></html>";
    let app = common::spawn_with_web(&[
        ("index.html", index),
        ("_app/immutable/entry.abc.js", b"console.log('plain')"),
        ("_app/immutable/entry.abc.js.br", b"BROTLI-BYTES"),
        ("favicon.png", b"PNG"),
    ])
    .await;
    let http = reqwest::Client::new();
    let get = |path: &str, enc: Option<&str>| {
        let mut r = http.get(format!("{}{path}", app.base));
        if let Some(e) = enc {
            r = r.header("accept-encoding", e);
        }
        r.send()
    };

    let res = get("/", None).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()["cache-control"], "no-cache");
    // The CSP allows exactly the inline bootstrap script by hash.
    let csp = res.headers()[CONTENT_SECURITY_POLICY]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(
        csp.contains("'sha256-jajxeYVIwRnpYeIdQAnrCVaykHVFfL+sKIgsbVjP93M='"),
        "{csp}"
    );
    // Plain-http media works on plain-http deployments (LAN without TLS).
    for directive in [
        "img-src 'self' https: http:;",
        "media-src 'self' blob: https: http:;",
        "connect-src 'self' https: http:;",
    ] {
        assert!(csp.contains(directive), "{csp}");
    }
    assert!(res.text().await.unwrap().contains("window.boot"));

    // Client-side routes fall back to index.html.
    let res = get("/room/abc123", None).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()["cache-control"], "no-cache");
    assert!(res.text().await.unwrap().contains("window.boot"));

    // Fingerprinted assets: immutable, precompressed variant when accepted.
    let res = get("/_app/immutable/entry.abc.js", Some("br"))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        res.headers()["cache-control"],
        "public, max-age=31536000, immutable"
    );
    assert_eq!(res.headers()["content-encoding"], "br");
    let res = get("/_app/immutable/entry.abc.js", None).await.unwrap();
    assert_eq!(res.text().await.unwrap(), "console.log('plain')");

    // Missing files with an extension, and missing build assets, are real 404s.
    assert_eq!(
        get("/missing.png", None).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get("/_app/immutable/nope.js", None).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get("/favicon.png", None).await.unwrap().status(),
        StatusCode::OK
    );
    // The API is never shadowed by the SPA.
    let res = get("/api/nope", None).await.unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        res.json::<serde_json::Value>().await.unwrap()["error"]["code"],
        "not_found"
    );
}

/// Signs up through a fresh invite; returns the response status and body.
async fn register_with(
    admin: &common::Client,
    anon: &common::Client,
    username: &str,
    password: &str,
) -> (StatusCode, serde_json::Value) {
    let (s, v) = admin.post("/api/admin/invites", json!({})).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let code = v["invite"]["code"].as_str().unwrap().to_owned();
    anon.post(
        "/api/auth/register",
        json!({ "code": code, "username": username, "password": password }),
    )
    .await
}

/// Every place a password is set: admin create, admin reset, invite sign-up, own change.
async fn password_paths(app: &common::TestApp, password: &str, tag: &str) -> Vec<StatusCode> {
    let admin = app.admin().await;
    let mut out = Vec::new();
    let (s, _) = admin
        .post(
            "/api/admin/users",
            json!({ "username": format!("new-{tag}"), "password": password }),
        )
        .await;
    out.push(s);
    let (_, id) = app.user(&admin, &format!("reset-{tag}"), json!({})).await;
    let (s, _) = admin
        .patch(
            &format!("/api/admin/users/{id}"),
            json!({ "password": password }),
        )
        .await;
    out.push(s);
    let (s, _) = register_with(&admin, &app.client(), &format!("inv-{tag}"), password).await;
    out.push(s);
    let (me, _) = app.user(&admin, &format!("self-{tag}"), json!({})).await;
    let (s, _) = me
        .post(
            "/api/auth/password",
            json!({ "current": "password-123", "new": password }),
        )
        .await;
    out.push(s);
    out
}

#[tokio::test]
async fn password_minimum_is_configurable() {
    // Default in private mode: any non-empty password, even "1234" or "a".
    let app = common::spawn().await;
    let (s, v) = app.client().get("/api/meta").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["passwordMinLength"], 1);
    assert!(v["version"].is_string());
    let created = [
        StatusCode::CREATED,
        StatusCode::OK,
        StatusCode::OK,
        StatusCode::NO_CONTENT,
    ];
    assert_eq!(password_paths(&app, "1234", "a").await, created);
    assert_eq!(password_paths(&app, "a", "b").await, created);
    let mut c = app.client();
    c.login("new-a", "1234").await;
    c.login("inv-b", "a").await;
    c.login("self-b", "a").await;
    let empty = vec![StatusCode::BAD_REQUEST; 4];
    assert_eq!(password_paths(&app, "", "c").await, empty);

    // SAMEFRAME_PASSWORD_MIN_LENGTH=10: nine characters are refused everywhere, with the
    // minimum in the message.
    let app = common::spawn_with_env(&[("SAMEFRAME_PASSWORD_MIN_LENGTH", "10")]).await;
    assert_eq!(
        app.client().get("/api/meta").await.1["passwordMinLength"],
        10
    );
    assert_eq!(
        password_paths(&app, "123456789", "d").await,
        vec![StatusCode::BAD_REQUEST; 4]
    );
    let admin = app.admin().await;
    let (_, v) = admin
        .post(
            "/api/admin/users",
            json!({ "username": "shorty", "password": "123456789" }),
        )
        .await;
    let msg = v["error"]["message"].as_str().unwrap();
    assert!(msg.contains("10"), "{msg}");
    let (_, v) = register_with(&admin, &app.client(), "shorty", "123456789").await;
    assert!(v["error"]["message"].as_str().unwrap().contains("10"));
    assert_eq!(password_paths(&app, "1234567890", "e").await, created);
}

#[tokio::test]
async fn admin_bootstrap_password_follows_the_minimum() {
    let config = |dir: &std::path::Path, min: Option<&str>, pw: &str| {
        let data = dir.to_str().unwrap().to_owned();
        let (min, pw) = (min.map(str::to_owned), pw.to_owned());
        sameframe_server::config::Config::from_lookup(move |k| match k {
            "SAMEFRAME_DATA_DIR" => Some(data.clone()),
            "SAMEFRAME_STATIC_DIR" => Some(format!("{data}/web")),
            "SAMEFRAME_ADMIN_PASSWORD" => Some(pw.clone()),
            "SAMEFRAME_PASSWORD_MIN_LENGTH" => min.clone(),
            // The default minimum below is private mode's.
            "SAMEFRAME_MODE" => Some("private".into()),
            _ => None,
        })
        .unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let e = sameframe_server::build(config(dir.path(), Some("10"), "123456789"))
        .await
        .err()
        .expect("a short admin password is refused");
    let e = format!("{e:#}");
    assert!(
        e.contains("SAMEFRAME_ADMIN_PASSWORD") && e.contains("10"),
        "{e}"
    );

    let dir = tempfile::tempdir().unwrap();
    let (router, state) = sameframe_server::build(config(dir.path(), None, "1234"))
        .await
        .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    tokio::spawn(sameframe_server::serve(
        listener,
        router,
        state,
        async move {
            let _ = stopped.await;
        },
    ));
    let mut c = common::Client {
        http: reqwest::Client::new(),
        base: format!("http://{addr}"),
        addr,
        cookie: None,
    };
    c.login("admin", "1234").await;
    let _ = stop.send(());
}
