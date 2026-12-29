//! Production edition, part 2b (PRODUCTION.md §3.3, §10): public room links and guests, both
//! modes — the deny-by-default guest session, seats, permissions, removal and cleanup.

mod common;

use std::collections::BTreeSet;
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use common::{Client, TestApp};
use reqwest::header::SET_COOKIE;
use reqwest::{Method, StatusCode};
use sameframe_server::auth::guard::{GUEST_ALLOWLIST, GuestRule};
use serde_json::{Value, json};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

const HOUR_MS: i64 = 60 * 60 * 1000;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

async fn production() -> TestApp {
    common::spawn_with_env(&[("SAMEFRAME_MODE", "production")]).await
}

/// A private server whose site setting allows public links.
async fn private_with_links() -> (TestApp, Client) {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (s, v) = admin
        .patch("/api/admin/site", json!({ "guestLinks": true }))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    (app, admin)
}

async fn signup(app: &TestApp, username: &str) -> (Client, String) {
    let mut c = app.client();
    let body = json!({ "username": username, "email": format!("{username}@example.com"),
                       "password": "password-123" });
    let (s, v, h) = c.send(Method::POST, "/api/auth/signup", Some(body)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    c.cookie = Some(cookie_of(&h));
    (c, v["user"]["id"].as_str().unwrap().to_owned())
}

fn cookie_of(h: &reqwest::header::HeaderMap) -> String {
    let c = h[SET_COOKIE].to_str().unwrap();
    c.split(';').next().unwrap().to_owned()
}

/// A visible plan: 1 GB, 4 people, 3 rooms, everything but public links; `extra` overrides.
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

/// A `ready` library file written straight to the database and the disk. Returns its id.
async fn add_file(app: &TestApp, db: &sqlx::SqlitePool, owner: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = format!("fg{:x}{}", now_ms(), NEXT.fetch_add(1, Ordering::Relaxed));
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

async fn wait_status(c: &Client, path: &str, want: StatusCode) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let got = range_status(c, path).await;
        if got == want {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "{path}: still {got}, wanted {want}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// Switches the public link on; returns the token.
async fn enable_link(owner: &Client, room: &str) -> String {
    let (s, v) = owner
        .patch(
            &format!("/api/rooms/{room}"),
            json!({ "settings": { "guestAccess": true } }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    token_of(&v["room"])
}

fn token_of(room: &Value) -> String {
    let link = room["guestLink"].as_str().expect("guestLink");
    link.strip_prefix("/g/").expect("/g/ prefix").to_owned()
}

/// `POST /guest/{token}` from `c`; on success the client carries the new cookie.
async fn join_as(c: &mut Client, token: &str, name: &str) -> (StatusCode, Value) {
    let (s, v, h) = c
        .send(
            Method::POST,
            &format!("/api/guest/{token}"),
            Some(json!({ "displayName": name })),
        )
        .await;
    if h.contains_key(SET_COOKIE) {
        c.cookie = Some(cookie_of(&h));
    }
    (s, v)
}

/// A new guest of `token`'s room: the client and the guest's id.
async fn guest(app: &TestApp, token: &str, name: &str) -> (Client, String) {
    let mut c = app.client();
    let (s, v) = join_as(&mut c, token, name).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    (c, v["user"]["id"].as_str().unwrap().to_owned())
}

async fn guest_count(admin: &Client) -> i64 {
    admin.get("/api/admin/stats").await.1["guests"]
        .as_i64()
        .unwrap()
}

fn find<'a>(seen: &'a [Value], t: &str) -> Option<&'a Value> {
    seen.iter().find(|m| m["t"] == t)
}

// ----------------------------------------------------------------------- switching on

#[tokio::test]
async fn the_link_follows_the_site_setting_in_private_mode() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (sam, _) = app.user(&admin, "sam", json!({})).await;
    let (bob, _) = app.user(&admin, "bob", json!({})).await;
    let room = sam.create_room("Night").await;
    let path = format!("/api/rooms/{room}");
    let on = json!({ "settings": { "guestAccess": true } });

    // Off by default: 403 forbidden, also when creating a room with it.
    let (s, v) = sam.patch(&path, on.clone()).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    assert_eq!(v["error"]["code"], "forbidden");
    let (s, _) = sam
        .post(
            "/api/rooms",
            json!({ "name": "X", "settings": { "guestAccess": true } }),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    let (s, _) = admin
        .patch("/api/admin/site", json!({ "guestLinks": true }))
        .await;
    assert_eq!(s, StatusCode::OK);
    let token = enable_link(&sam, &room).await;
    assert_eq!(token.len(), 22);
    // The link is for the owner and admins only.
    let (_, v) = admin.get(&path).await;
    assert_eq!(v["room"]["guestLink"], format!("/g/{token}"));
    let (_, v) = bob.get(&path).await;
    assert_eq!(v["room"]["guestLink"], Value::Null);
    assert_eq!(v["room"]["settings"]["guestAccess"], true);
    // The room state refuses to switch it either way (REST does that).
    let (mut ws, _) = sam.ws(&room).await;
    ws.send(json!({ "t": "room.update", "settings": { "guestAccess": false }, "id": 4 }))
        .await;
    let e = ws.recv_t("error").await;
    assert_eq!(e["re"], 4);

    let (s, v) = sam
        .post(
            "/api/rooms",
            json!({ "name": "Open", "settings": { "guestAccess": true } }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert!(v["room"]["guestLink"].as_str().unwrap().starts_with("/g/"));

    // Switched off by the operator: the links stop working, nothing flips in the rooms.
    let (s, _) = admin
        .patch("/api/admin/site", json!({ "guestLinks": false }))
        .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = app.client().get(&format!("/api/guest/{token}")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_link_follows_the_plan_in_production_mode() {
    let app = production().await;
    let admin = app.admin().await;
    let without = plan(&admin, "Basic", json!({})).await;
    let with = plan(&admin, "Party", json!({ "publicLinks": true })).await;
    let (alice, a_id) = signup(&app, "alice").await;
    grant(&admin, &a_id, &without).await;
    let room = alice.create_room("Night").await;
    let path = format!("/api/rooms/{room}");
    let on = json!({ "settings": { "guestAccess": true } });

    let (s, v) = alice.patch(&path, on.clone()).await;
    assert_eq!(s, StatusCode::PAYMENT_REQUIRED, "{v}");
    assert_eq!(v["error"]["code"], "plan_required");
    // An admin acting on her room does not change what her plan allows.
    let (s, _) = admin.patch(&path, on.clone()).await;
    assert_eq!(s, StatusCode::PAYMENT_REQUIRED);

    grant(&admin, &a_id, &with).await;
    let token = enable_link(&alice, &room).await;
    let (s, v) = app.client().get(&format!("/api/guest/{token}")).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["room"]["id"], room);
    assert_eq!(v["room"]["capacity"], 4);

    // The plan loses public links: the link dies at the next attempt, and is not shown.
    grant(&admin, &a_id, &without).await;
    let (s, _) = app.client().get(&format!("/api/guest/{token}")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = join_as(&mut app.client(), &token, "Late").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, v) = alice.get(&path).await;
    assert_eq!(v["room"]["guestLink"], Value::Null);
    assert_eq!(v["room"]["settings"]["guestAccess"], true);
    // Back on the plan: the same link works again.
    grant(&admin, &a_id, &with).await;
    let (s, _) = app.client().get(&format!("/api/guest/{token}")).await;
    assert_eq!(s, StatusCode::OK);

    // The plan runs out: the room is suspended (402), not a dead link.
    let db = open_db(&app).await;
    sqlx::query("UPDATE subscriptions SET expires_at = ? WHERE user_id = ?")
        .bind(now_ms() - 1)
        .bind(&a_id)
        .execute(&db)
        .await
        .unwrap();
    let (s, v) = app.client().get(&format!("/api/guest/{token}")).await;
    assert_eq!(s, StatusCode::PAYMENT_REQUIRED, "{v}");
    let (s, _) = join_as(&mut app.client(), &token, "Late").await;
    assert_eq!(s, StatusCode::PAYMENT_REQUIRED);

    // Admins' own rooms always may.
    let mine = admin.create_room("Admin's").await;
    enable_link(&admin, &mine).await;
}

// ----------------------------------------------------------------------- joining

#[tokio::test]
async fn joining_by_link() {
    let (app, admin) = private_with_links().await;
    let (sam, sam_id) = app.user(&admin, "sam", json!({})).await;
    let (bob, bob_id) = app.user(&admin, "bob", json!({})).await;
    let room = sam.create_room("Night").await;
    let token = enable_link(&sam, &room).await;

    // The token page.
    let anon = app.client();
    let (s, v) = anon.get(&format!("/api/guest/{token}")).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["room"]["name"], "Night");
    assert_eq!(v["room"]["owner"]["id"], sam_id);
    assert_eq!(v["room"]["online"], 0);
    assert_eq!(v["room"]["capacity"], Value::Null);
    assert_eq!(v["full"], false);
    let (s, _) = anon.get("/api/guest/nope").await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Names: 1–40 characters.
    for bad in ["", "   ", &"x".repeat(41), "a\u{7}b"] {
        let (s, v) = join_as(&mut app.client(), &token, bad).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{bad:?}: {v}");
    }
    let mut g = app.client();
    let (s, v) = join_as(&mut g, &token, "  Visitor ").await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["roomId"], room);
    let user = &v["user"];
    let gid = user["id"].as_str().unwrap().to_owned();
    assert_eq!(user["guest"], true);
    assert_eq!(user["guestRoomId"], room);
    assert_eq!(user["displayName"], "Visitor");
    assert_eq!(user["role"], "user");
    assert!(user["username"].as_str().unwrap().starts_with("guest-"));
    for cap in [
        "canCreateRooms",
        "canUpload",
        "canDownload",
        "canManageLibrary",
    ] {
        assert_eq!(user[cap], false, "{cap}");
    }
    let (s, v) = g.get("/api/auth/me").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["user"]["guest"], true);
    assert_eq!(v["user"]["guestRoomId"], room);
    let (s, v) = g.get(&format!("/api/rooms/{room}")).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["room"]["guestLink"], Value::Null);
    // The 24-hour cookie.
    let (_, _, h) = g
        .send(
            Method::POST,
            &format!("/api/guest/{token}"),
            Some(json!({ "displayName": "Visitor" })),
        )
        .await;
    assert!(
        !h.contains_key(SET_COOKIE),
        "a returning guest keeps their cookie"
    );

    // Guests are no accounts: not listed, counted apart, cannot sign in.
    assert_eq!(guest_count(&admin).await, 1);
    let (_, v) = admin.get("/api/admin/users").await;
    assert!(
        v["users"]
            .as_array()
            .unwrap()
            .iter()
            .all(|u| u["id"] != gid.as_str())
    );
    let (_, stats) = admin.get("/api/admin/stats").await;
    assert_eq!(stats["users"], 3);
    let username = user["username"].as_str().unwrap();
    let (s, _) = app.client().try_login(username, "!guest").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    // The same guest comes back as themselves; an account gets itself, nothing created.
    let (s, v) = join_as(&mut g, &token, "Visitor").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["user"]["id"], gid.as_str());
    let mut b = bob;
    let (s, v) = join_as(&mut b, &token, "Bob").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["user"]["id"], bob_id);
    assert_eq!(v["roomId"], room);
    assert_eq!(guest_count(&admin).await, 1);

    // A guest of another room is replaced.
    let other = sam.create_room("Other").await;
    let other_token = enable_link(&sam, &other).await;
    let (s, v) = join_as(&mut g, &other_token, "Visitor").await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_ne!(v["user"]["id"], gid.as_str());
    assert_eq!(guest_count(&admin).await, 1);

    // The room goes, its guests with it.
    let (s, _) = sam.delete(&format!("/api/rooms/{other}")).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(guest_count(&admin).await, 0);
    let (s, _) = g.get("/api/auth/me").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    // A locked room takes no new guests.
    let (s, _) = sam
        .patch(
            &format!("/api/rooms/{room}"),
            json!({ "settings": { "locked": true } }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let (s, v) = join_as(&mut app.client(), &token, "Late").await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    assert!(v["error"]["message"].as_str().unwrap().contains("locked"));
}

#[tokio::test]
async fn guest_joins_are_rate_limited() {
    let (app, admin) = private_with_links().await;
    let room = admin.create_room("Night").await;
    let token = enable_link(&admin, &room).await;
    for i in 0..10 {
        guest(&app, &token, &format!("G{i}")).await;
    }
    let (s, v) = join_as(&mut app.client(), &token, "One more").await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS, "{v}");
    // Invalid names do not count, and the token page is not limited.
    let (s, _) = app.client().get(&format!("/api/guest/{token}")).await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn guests_take_seats() {
    let app = production().await;
    let admin = app.admin().await;
    let p = plan(
        &admin,
        "Duo",
        json!({ "maxViewers": 2, "publicLinks": true }),
    )
    .await;
    let (alice, a_id) = signup(&app, "alice").await;
    let (carol, _) = signup(&app, "carol").await;
    grant(&admin, &a_id, &p).await;
    let room = alice.create_room("Night").await;
    let token = enable_link(&alice, &room).await;
    let (_a_ws, _) = alice.ws(&room).await;

    let (mut g, _) = guest(&app, &token, "Gus").await;
    let (_g_ws, hello) = g.ws(&room).await;
    assert!(hello.to_string().contains("\"guest\":true"), "{hello}");

    // Two of two: the page says so, a new guest and an account are refused.
    let (_, v) = app.client().get(&format!("/api/guest/{token}")).await;
    assert_eq!(v["full"], true);
    assert_eq!(v["room"]["online"], 2);
    let (s, v) = join_as(&mut app.client(), &token, "Third").await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    assert_eq!(v["error"]["code"], "room_full");
    assert_eq!(carol.ws_refused(&room, true).await, 403);
    // The seated guest is still welcome.
    let (s, _) = join_as(&mut g, &token, "Gus").await;
    assert_eq!(s, StatusCode::OK);
}

// ----------------------------------------------------------------------- the allowlist

/// Every route of the API, as `(method, path under /api)`. The test proves this list
/// complete against the source (`.route(…)` calls), so a new route cannot be missed.
const ROUTES: &[(&str, &str)] = &[
    ("GET", "/health"),
    ("GET", "/meta"),
    ("POST", "/auth/login"),
    ("POST", "/auth/logout"),
    ("GET", "/auth/me"),
    ("PATCH", "/auth/me"),
    ("POST", "/auth/password"),
    ("POST", "/auth/register"),
    ("GET", "/invites/{code}"),
    ("POST", "/auth/signup"),
    ("GET", "/site"),
    ("GET", "/site/legal/{doc}"),
    ("GET", "/admin/site"),
    ("PATCH", "/admin/site"),
    ("GET", "/guest/{token}"),
    ("POST", "/guest/{token}"),
    ("GET", "/account"),
    ("POST", "/account/delete"),
    ("GET", "/billing/orders"),
    ("POST", "/billing/orders"),
    ("GET", "/billing/orders/{id}"),
    ("PATCH", "/billing/orders/{id}"),
    ("POST", "/billing/orders/{id}/cancel"),
    ("POST", "/billing/redeem"),
    ("POST", "/billing/stripe/webhook"),
    ("POST", "/demo"),
    ("GET", "/admin/users"),
    ("POST", "/admin/users"),
    ("PATCH", "/admin/users/{id}"),
    ("DELETE", "/admin/users/{id}"),
    ("GET", "/admin/invites"),
    ("POST", "/admin/invites"),
    ("DELETE", "/admin/invites/{code}"),
    ("GET", "/admin/stats"),
    ("GET", "/admin/plans"),
    ("POST", "/admin/plans"),
    ("PATCH", "/admin/plans/{id}"),
    ("DELETE", "/admin/plans/{id}"),
    ("GET", "/admin/orders"),
    ("POST", "/admin/orders/{id}/paid"),
    ("POST", "/admin/orders/{id}/cancel"),
    ("GET", "/admin/vouchers"),
    ("POST", "/admin/vouchers"),
    ("DELETE", "/admin/vouchers/{code}"),
    ("POST", "/admin/users/{id}/subscription"),
    ("GET", "/rooms"),
    ("POST", "/rooms"),
    ("GET", "/rooms/{id}"),
    ("PATCH", "/rooms/{id}"),
    ("DELETE", "/rooms/{id}"),
    ("GET", "/rooms/{id}/ws"),
    ("POST", "/rooms/{id}/guest-link/reset"),
    ("POST", "/media/resolve"),
    ("GET", "/library"),
    ("GET", "/library/search"),
    ("GET", "/library/folders"),
    ("POST", "/folders"),
    ("PATCH", "/folders/{id}"),
    ("DELETE", "/folders/{id}"),
    ("GET", "/files/{id}"),
    ("PATCH", "/files/{id}"),
    ("DELETE", "/files/{id}"),
    ("POST", "/files/{id}/convert"),
    ("GET", "/files/{id}/stream"),
    ("GET", "/files/{id}/download"),
    ("GET", "/files/{id}/thumb"),
    ("GET", "/files/{id}/subtitles"),
    ("POST", "/files/{id}/subtitles"),
    ("GET", "/subtitles/{id}"),
    ("PATCH", "/subtitles/{id}"),
    ("DELETE", "/subtitles/{id}"),
    ("PUT", "/subtitles/{id}/encoding"),
    ("POST", "/uploads"),
    ("GET", "/uploads/{id}"),
    ("PATCH", "/uploads/{id}"),
    ("DELETE", "/uploads/{id}"),
    ("POST", "/uploads/{id}/complete"),
    ("GET", "/downloads"),
    ("POST", "/downloads"),
    ("POST", "/downloads/probe"),
    ("DELETE", "/downloads/{id}"),
    ("POST", "/downloads/{id}/start"),
    ("POST", "/downloads/{id}/cancel"),
    ("POST", "/downloads/{id}/retry"),
    ("GET", "/events"),
];

/// Every `(method, path)` registered with `.route(path, method(…).method(…))` in the
/// server's source.
fn routes_in_source() -> BTreeSet<(String, String)> {
    fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(std::fs::read_to_string(&path).unwrap());
            }
        }
    }
    let mut sources = Vec::new();
    walk(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut sources,
    );
    let methods = ["get", "post", "put", "patch", "delete"];
    let mut found = BTreeSet::new();
    for src in &sources {
        let mut rest = src.as_str();
        while let Some(at) = rest.find(".route(") {
            rest = &rest[at + ".route(".len()..];
            let open = rest.find('"').unwrap();
            let close = open + 1 + rest[open + 1..].find('"').unwrap();
            let path = rest[open + 1..close].to_owned();
            // The method calls at the top level of this `.route(…)`.
            let bytes = rest.as_bytes();
            let mut depth = 1;
            let mut i = close + 1;
            let mut ident = String::new();
            while depth > 0 {
                let c = bytes[i] as char;
                match c {
                    '(' => {
                        if depth == 1 && methods.contains(&ident.as_str()) {
                            found.insert((ident.to_uppercase(), path.clone()));
                        }
                        depth += 1;
                        ident.clear();
                    }
                    ')' => {
                        depth -= 1;
                        ident.clear();
                    }
                    c if c.is_ascii_alphanumeric() || c == '_' => ident.push(c),
                    _ => ident.clear(),
                }
                i += 1;
            }
        }
    }
    found
}

#[tokio::test]
async fn every_route_refuses_a_guest_unless_allowlisted() {
    // The list is the router's: nothing missing, nothing extra.
    let listed: BTreeSet<(String, String)> = ROUTES
        .iter()
        .map(|(m, p)| ((*m).to_owned(), (*p).to_owned()))
        .collect();
    assert_eq!(listed.len(), ROUTES.len(), "duplicates in ROUTES");
    assert_eq!(
        routes_in_source(),
        listed,
        "ROUTES differs from the routes in the source"
    );
    for (m, p, _) in GUEST_ALLOWLIST {
        assert!(
            listed.contains(&((*m).to_owned(), (*p).to_owned())),
            "allowlisted {m} {p} is no route"
        );
    }

    // Production mode mounts every route.
    let app = production().await;
    let admin = app.admin().await;
    let room = admin.create_room("Night").await;
    let other = admin.create_room("Other").await;
    let token = enable_link(&admin, &room).await;
    let (g, gid) = guest(&app, &token, "Gus").await;

    // Signing out ends the guest: last.
    let logout = ("POST", "/auth/logout");
    let order = ROUTES
        .iter()
        .filter(|r| **r != logout)
        .chain(std::iter::once(&logout));
    for (method, path) in order {
        let rule = GUEST_ALLOWLIST
            .iter()
            .find(|(m, p, _)| m == method && p == path)
            .map(|(_, _, r)| *r);
        let method = Method::from_str(method).unwrap();
        // Own room first: even then, anything not allowlisted is refused.
        let concrete = path
            .replace("{id}", &room)
            .replace("{token}", &token)
            .replace("{code}", "x")
            .replace("{doc}", "terms");
        let body = (method != Method::GET).then(|| json!({}));
        let (s, v, _) = g
            .send(method.clone(), &format!("/api{concrete}"), body)
            .await;
        match rule {
            None => assert_eq!(s, StatusCode::FORBIDDEN, "{method} {path}: {v}"),
            Some(_) => assert_ne!(
                (s, v["error"]["message"].as_str()),
                (
                    StatusCode::FORBIDDEN,
                    Some("Guests cannot do that. Sign in or create an account.")
                ),
                "{method} {path}"
            ),
        }
        if rule == Some(GuestRule::OwnRoom) {
            let elsewhere = path.replace("{id}", &other);
            let (s, _) = g.get(&format!("/api{elsewhere}")).await;
            assert_eq!(s, StatusCode::FORBIDDEN, "{path} of another room");
        }
    }
    // The logout at the end of the walk ended the guest.
    assert_eq!(g.get("/api/auth/me").await.0, StatusCode::UNAUTHORIZED);
    let db = open_db(&app).await;
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE id = ?")
        .bind(&gid)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

// ----------------------------------------------------------------------- in the room

#[tokio::test]
async fn a_guest_watches_what_the_room_plays_and_nothing_else() {
    let app = production().await;
    let admin = app.admin().await;
    let p = plan(&admin, "Party", json!({ "publicLinks": true })).await;
    let (alice, a_id) = signup(&app, "alice").await;
    grant(&admin, &a_id, &p).await;
    let db = open_db(&app).await;
    let film = add_file(&app, &db, &a_id).await;
    let other = add_file(&app, &db, &a_id).await;
    let room = alice.create_room("Night").await;
    let token = enable_link(&alice, &room).await;
    let (mut a_ws, _) = alice.ws(&room).await;
    a_ws.send(json!({ "t": "queue.add", "fileId": film })).await;
    a_ws.recv_t("playback").await;

    let (g, _) = guest(&app, &token, "Gus").await;
    let stream = |f: &str| format!("/api/files/{f}/stream");
    // Not before being in the room.
    assert_eq!(
        range_status(&g, &stream(&film)).await,
        StatusCode::NOT_FOUND
    );
    let (_g_ws, _) = g.ws(&room).await;
    wait_status(&g, &stream(&film), StatusCode::PARTIAL_CONTENT).await;
    let (s, _) = g.get(&format!("/api/files/{film}/thumb")).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        range_status(&g, &stream(&other)).await,
        StatusCode::NOT_FOUND
    );
    for path in [
        "/api/library".to_owned(),
        format!("/api/files/{film}"),
        format!("/api/files/{film}/download"),
        "/api/rooms".to_owned(),
        "/api/account".to_owned(),
        "/api/demo".to_owned(),
    ] {
        let (s, _) = g.get(&path).await;
        assert!(
            s == StatusCode::FORBIDDEN || s == StatusCode::METHOD_NOT_ALLOWED,
            "{path}: {s}"
        );
    }
    let (s, _) = g.post("/api/demo", json!({})).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    // The room's thumbnail is not for a guest who could not load it outside the room.
    let (_, v) = g.get(&format!("/api/rooms/{room}")).await;
    assert_eq!(v["room"]["nowPlaying"]["thumbnail"], Value::Null);
    let (_, v) = alice.get(&format!("/api/rooms/{room}")).await;
    assert!(v["room"]["nowPlaying"]["thumbnail"].is_string(), "{v}");
}

#[tokio::test]
async fn guest_permissions_and_moderation() {
    let (app, admin) = private_with_links().await;
    let (sam, _) = app.user(&admin, "sam", json!({})).await;
    let room = sam.create_room("Night").await;
    let token = enable_link(&sam, &room).await;
    let (mut s_ws, _) = sam.ws(&room).await;

    let (g, gid) = guest(&app, &token, "Gus").await;
    let (mut g_ws, hello) = g.ws(&room).await;
    // Control and queue off whatever the room defaults are; chat and call follow them.
    let perms = &hello["self"]["perms"];
    assert_eq!(
        (
            &perms["control"],
            &perms["queue"],
            &perms["chat"],
            &perms["call"]
        ),
        (&json!(false), &json!(false), &json!(true), &json!(true)),
        "{hello}"
    );
    g_ws.send(json!({ "t": "queue.add", "url": "https://example.com/a.mp4", "id": 1 }))
        .await;
    assert_eq!(g_ws.recv_t("error").await["code"], "forbidden");

    // The owner grants control as for anyone.
    s_ws.send(json!({ "t": "member.perms", "userId": gid, "overrides": { "control": true } }))
        .await;
    let me = g_ws.recv_t("self").await;
    assert_eq!(me["self"]["perms"]["control"], true);
    assert_eq!(me["self"]["perms"]["queue"], false);

    // Never a moderator, never the owner.
    s_ws.send(json!({ "t": "member.role", "userId": gid, "role": "moderator", "id": 2 }))
        .await;
    let e = s_ws.recv_t("error").await;
    assert_eq!(
        (e["code"].as_str(), e["re"].as_i64()),
        (Some("forbidden"), Some(2))
    );
    s_ws.send(json!({ "t": "room.transfer", "userId": gid, "id": 3 }))
        .await;
    let e = s_ws.recv_t("error").await;
    assert_eq!(
        (e["code"].as_str(), e["re"].as_i64()),
        (Some("forbidden"), Some(3))
    );

    // Chat survives the guest.
    g_ws.send(json!({ "t": "chat", "text": "hi" })).await;
    s_ws.recv_t("chat").await;

    // Kicked: the guest, their session and membership are gone.
    s_ws.send(json!({ "t": "member.kick", "userId": gid }))
        .await;
    let (seen, code) = g_ws.closed().await;
    assert_eq!(find(&seen, "kicked").unwrap()["reason"], "kick");
    assert_eq!(code, Some(4001));
    common::wait_json(&admin, "/api/admin/stats", Duration::from_secs(5), |v| {
        v["guests"] == 0
    })
    .await;
    let (s, _) = g.get("/api/auth/me").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    // The history keeps the line by the guest.
    let (_, hello) = sam.ws(&room).await;
    let chat = hello["chat"].as_array().unwrap();
    assert!(
        chat.iter()
            .any(|m| m["text"] == "hi" && m["user"]["guest"] == true)
    );

    // Banned: the same.
    let (g2, _) = guest(&app, &token, "Gwen").await;
    let (mut g2_ws, _) = g2.ws(&room).await;
    let gid2 = g2.get("/api/auth/me").await.1["user"]["id"].clone();
    s_ws.send(json!({ "t": "member.ban", "userId": gid2 }))
        .await;
    let (seen, _) = g2_ws.closed().await;
    assert_eq!(find(&seen, "kicked").unwrap()["reason"], "ban");
    common::wait_json(&admin, "/api/admin/stats", Duration::from_secs(5), |v| {
        v["guests"] == 0
    })
    .await;
    // A guest is never kept as a ban.
    let (_, hello) = sam.ws(&room).await;
    assert_eq!(hello["bans"], json!([]), "{hello}");
}

#[tokio::test]
async fn switching_off_or_resetting_the_link_removes_guests() {
    let (app, admin) = private_with_links().await;
    let (sam, _) = app.user(&admin, "sam", json!({})).await;
    let room = sam.create_room("Night").await;
    let path = format!("/api/rooms/{room}");
    let token = enable_link(&sam, &room).await;

    let (g, _) = guest(&app, &token, "Gus").await;
    let (mut g_ws, _) = g.ws(&room).await;
    let (s, v) = sam
        .patch(&path, json!({ "settings": { "guestAccess": false } }))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["room"]["guestLink"], Value::Null);
    let (seen, _) = g_ws.closed().await;
    assert_eq!(find(&seen, "kicked").unwrap()["reason"], "guest_access_off");
    assert_eq!(g.get("/api/auth/me").await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(guest_count(&admin).await, 0);
    let (s, _) = app.client().get(&format!("/api/guest/{token}")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // On again: the same link.
    assert_eq!(enable_link(&sam, &room).await, token);
    let (g, _) = guest(&app, &token, "Gwen").await;
    let (mut g_ws, _) = g.ws(&room).await;

    // Reset: a new token, the old one is dead, the guests are gone.
    let (s, v) = sam
        .post(&format!("/api/rooms/{room}/guest-link/reset"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let fresh = token_of(&v["room"]);
    assert_ne!(fresh, token);
    let (seen, _) = g_ws.closed().await;
    assert_eq!(find(&seen, "kicked").unwrap()["reason"], "guest_access_off");
    assert_eq!(g.get("/api/auth/me").await.0, StatusCode::UNAUTHORIZED);
    let (s, _) = app.client().get(&format!("/api/guest/{token}")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    guest(&app, &fresh, "Gil").await;
    // Only the owner and admins may reset.
    let (bob, _) = app.user(&admin, "bob", json!({})).await;
    let (s, _) = bob
        .post(&format!("/api/rooms/{room}/guest-link/reset"), json!({}))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn guest_sessions_end_and_are_cleaned_up() {
    let (app, admin) = private_with_links().await;
    let room = admin.create_room("Night").await;
    let token = enable_link(&admin, &room).await;

    // Signing out ends the guest.
    let (g, _) = guest(&app, &token, "Gus").await;
    let (s, _) = g.post("/api/auth/logout", json!({})).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(guest_count(&admin).await, 0);

    // 24 hours, not sliding.
    let (g, gid) = guest(&app, &token, "Gwen").await;
    let (_, _, h) = g.send(Method::GET, "/api/auth/me", None).await;
    assert!(!h.contains_key(SET_COOKIE));
    let db = open_db(&app).await;
    let expires: i64 = sqlx::query_scalar("SELECT expires_at FROM sessions WHERE user_id = ?")
        .bind(&gid)
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(expires <= now_ms() + 24 * HOUR_MS && expires > now_ms() + 23 * HOUR_MS);
    // Make the session look used long ago, so the next request would re-stamp it.
    sqlx::query("UPDATE sessions SET last_used_at = 0 WHERE user_id = ?")
        .bind(&gid)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(g.get("/api/auth/me").await.0, StatusCode::OK);
    let after: i64 = sqlx::query_scalar("SELECT expires_at FROM sessions WHERE user_id = ?")
        .bind(&gid)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(after, expires, "a guest session does not slide");

    // The hourly task, a day later: the guest is gone, connected or not.
    let (mut g_ws, _) = g.ws(&room).await;
    let (_admin_ws, _) = admin.ws(&room).await;
    sameframe_server::housekeeping::hourly(&app.state, now_ms() + 25 * HOUR_MS).await;
    assert_eq!(guest_count(&admin).await, 0);
    let (seen, _) = g_ws.closed().await;
    assert_eq!(find(&seen, "kicked").unwrap()["reason"], "signed_out");
    // Accounts are untouched by it.
    assert_eq!(admin.get("/api/auth/me").await.0, StatusCode::OK);
}
