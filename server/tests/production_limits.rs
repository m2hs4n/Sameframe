//! Production edition, part 2a (PRODUCTION.md §3.1, §4.3, §5, §10): library privacy, the
//! byte-serving rule, storage quotas, room limits, suspension, seats, calls, account
//! deletion and e-mail changes.

mod common;

use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use common::{Client, TestApp};
use reqwest::header::SET_COOKIE;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

async fn production_with(env: &[(&str, &str)]) -> TestApp {
    let mut all = vec![("SAMEFRAME_MODE", "production")];
    all.extend_from_slice(env);
    common::spawn_with_env(&all).await
}

async fn production() -> TestApp {
    production_with(&[]).await
}

/// Signs up `username` (production) and returns the signed-in client and the user's id.
async fn signup(app: &TestApp, username: &str) -> (Client, String) {
    let mut c = app.client();
    let body = json!({ "username": username, "email": format!("{username}@example.com"),
                       "password": "password-123" });
    let (s, v, h) = c.send(Method::POST, "/api/auth/signup", Some(body)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let cookie = h[SET_COOKIE].to_str().unwrap();
    c.cookie = Some(cookie.split(';').next().unwrap().to_owned());
    let id = v["user"]["id"].as_str().unwrap().to_owned();
    (c, id)
}

/// A visible plan; `extra` overrides the defaults (1 GB, 4 people, 3 rooms, everything on).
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

/// Gives `uid` the plan through the admin grant.
async fn grant(admin: &Client, uid: &str, plan_id: &str) {
    let (s, v) = admin
        .post(
            &format!("/api/admin/users/{uid}/subscription"),
            json!({ "planId": plan_id }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
}

/// Opens the running server's database (WAL: safe next to the server's pool).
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

fn new_id(prefix: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    format!(
        "{prefix}{:x}{}",
        now_ms(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

fn shard(id: &str) -> &str {
    &id[..2]
}

/// A `ready` library file of `size` bytes with a thumbnail, written straight to the
/// database and the disk (no ffmpeg needed). Returns its id.
async fn add_file(
    app: &TestApp,
    db: &sqlx::SqlitePool,
    owner: Option<&str>,
    folder: Option<&str>,
    size: usize,
) -> String {
    let id = new_id("fi");
    let rel = format!("media/{}/{id}.mp4", shard(&id));
    let blob = app.data.join(&rel);
    std::fs::create_dir_all(blob.parent().unwrap()).unwrap();
    std::fs::write(&blob, vec![7u8; size]).unwrap();
    let thumb = app
        .data
        .join("thumbs")
        .join(shard(&id))
        .join(format!("{id}.webp"));
    std::fs::create_dir_all(thumb.parent().unwrap()).unwrap();
    std::fs::write(&thumb, b"RIFF....WEBP").unwrap();
    sqlx::query(
        "INSERT INTO files (id, folder_id, name, storage_path, size, mime, kind, status,
             thumb_at, owner_id, source, created_at)
         VALUES (?, ?, ?, ?, ?, 'video/mp4', 'video', 'ready', 1, ?, 'upload', ?)",
    )
    .bind(&id)
    .bind(folder)
    .bind(format!("film-{id}.mp4"))
    .bind(&rel)
    .bind(size as i64)
    .bind(owner)
    .bind(now_ms())
    .execute(db)
    .await
    .unwrap();
    id
}

fn blob_of(app: &TestApp, id: &str) -> std::path::PathBuf {
    app.data.join(format!("media/{}/{id}.mp4", shard(id)))
}

/// A subtitle track of `file`, written straight to the database and the disk.
async fn add_subtitle(app: &TestApp, db: &sqlx::SqlitePool, file: &str) -> String {
    let id = new_id("su");
    let rel = format!("media/{}/{id}.vtt", shard(&id));
    let path = app.data.join(&rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "WEBVTT\n\n00:00.000 --> 00:01.000\nHi\n").unwrap();
    sqlx::query(
        "INSERT INTO subtitles (id, file_id, label, language, origin, vtt_path, version,
             created_at)
         VALUES (?, ?, 'English', 'en', 'upload', ?, 'v1', ?)",
    )
    .bind(&id)
    .bind(file)
    .bind(&rel)
    .bind(now_ms())
    .execute(db)
    .await
    .unwrap();
    id
}

async fn status_of(c: &Client, path: &str) -> StatusCode {
    c.raw(Method::GET, path, &[("range", "bytes=0-1")], None)
        .await
        .0
}

/// Polls `path` until it answers `want` (the room actor publishes asynchronously).
async fn wait_status(c: &Client, path: &str, want: StatusCode) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let got = status_of(c, path).await;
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

fn ids(list: &Value) -> Vec<String> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|x| x["id"].as_str().unwrap().to_owned())
        .collect()
}

// --------------------------------------------------------------------- library privacy

#[tokio::test]
async fn a_second_user_finds_nothing_of_the_first() {
    let app = production_with(&[
        ("SAMEFRAME_YTDLP_BIN", "/bin/true"),
        ("SAMEFRAME_ALLOW_PRIVATE_DOWNLOADS", "true"),
    ])
    .await;
    let admin = app.admin().await;
    let p = plan(&admin, "Plus", json!({})).await;
    let (alice, a_id) = signup(&app, "alice").await;
    let (bob, b_id) = signup(&app, "bob").await;
    grant(&admin, &a_id, &p).await;
    grant(&admin, &b_id, &p).await;

    // Alice's library: a folder with a file and its subtitle, an open upload, a download.
    let (s, v) = alice.post("/api/folders", json!({ "name": "Films" })).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let folder = v["folder"]["id"].as_str().unwrap().to_owned();
    let db = open_db(&app).await;
    let file = add_file(&app, &db, Some(&a_id), Some(&folder), 1000).await;
    let sub = add_subtitle(&app, &db, &file).await;
    let mine = add_file(&app, &db, Some(&b_id), None, 10).await;
    let (s, v) = alice
        .post(
            "/api/uploads",
            json!({ "name": "x.mp4", "size": 10, "folderId": folder }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let upload = v["upload"]["id"].as_str().unwrap().to_owned();
    let (s, v) = alice
        .post(
            "/api/downloads",
            json!({ "url": "http://127.0.0.1/v", "folderId": folder, "hold": true }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let download = v["download"]["id"].as_str().unwrap().to_owned();

    // Every endpoint, with Alice's ids: 404.
    let calls: Vec<(Method, String, Option<Value>)> = vec![
        (Method::GET, format!("/api/library?folder={folder}"), None),
        (
            Method::POST,
            "/api/folders".into(),
            Some(json!({ "name": "Mine", "parentId": folder })),
        ),
        (
            Method::PATCH,
            format!("/api/folders/{folder}"),
            Some(json!({ "name": "Taken" })),
        ),
        (Method::DELETE, format!("/api/folders/{folder}"), None),
        (Method::GET, format!("/api/files/{file}"), None),
        (
            Method::PATCH,
            format!("/api/files/{file}"),
            Some(json!({ "name": "y.mp4" })),
        ),
        (Method::DELETE, format!("/api/files/{file}"), None),
        (
            Method::POST,
            format!("/api/files/{file}/convert"),
            Some(json!({})),
        ),
        (
            Method::PATCH,
            format!("/api/files/{mine}"),
            Some(json!({ "folderId": folder })),
        ),
        (Method::GET, format!("/api/files/{file}/subtitles"), None),
        (
            Method::PATCH,
            format!("/api/subtitles/{sub}"),
            Some(json!({ "label": "Mine" })),
        ),
        (
            Method::PUT,
            format!("/api/subtitles/{sub}/encoding"),
            Some(json!({ "encoding": "utf-8" })),
        ),
        (Method::DELETE, format!("/api/subtitles/{sub}"), None),
        (Method::GET, format!("/api/subtitles/{sub}.vtt"), None),
        (Method::GET, format!("/api/files/{file}/stream"), None),
        (Method::GET, format!("/api/files/{file}/download"), None),
        (Method::GET, format!("/api/files/{file}/thumb"), None),
        (Method::GET, format!("/api/uploads/{upload}"), None),
        (
            Method::POST,
            format!("/api/uploads/{upload}/complete"),
            Some(json!({})),
        ),
        (Method::DELETE, format!("/api/uploads/{upload}"), None),
        (
            Method::POST,
            "/api/uploads".into(),
            Some(json!({ "name": "y.mp4", "size": 5, "folderId": folder })),
        ),
        (
            Method::POST,
            "/api/downloads".into(),
            Some(json!({ "url": "http://127.0.0.1/w", "folderId": folder, "hold": true })),
        ),
        (
            Method::POST,
            format!("/api/downloads/{download}/start"),
            Some(json!({})),
        ),
        (
            Method::POST,
            format!("/api/downloads/{download}/cancel"),
            Some(json!({})),
        ),
        (
            Method::POST,
            format!("/api/downloads/{download}/retry"),
            Some(json!({})),
        ),
        (Method::DELETE, format!("/api/downloads/{download}"), None),
    ];
    for (method, path, body) in calls {
        let (s, v, _) = bob.send(method.clone(), &path, body).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{method} {path}: {v}");
    }
    let (s, _, _) = bob
        .raw(
            Method::PATCH,
            &format!("/api/uploads/{upload}?offset=0"),
            &[("content-type", "application/octet-stream")],
            Some(vec![1u8; 10]),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _, _) = bob
        .raw(
            Method::POST,
            &format!("/api/files/{file}/subtitles?filename=a.vtt"),
            &[("content-type", "text/vtt")],
            Some(b"WEBVTT\n\n00:00.000 --> 00:01.000\nx\n".to_vec()),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Lists show Bob only his own things.
    let (_, v) = bob.get("/api/library").await;
    assert_eq!(v["folders"], json!([]));
    assert_eq!(ids(&v["files"]), [mine.as_str()]);
    let (_, v) = bob.get("/api/library/search?q=film").await;
    assert_eq!(ids(&v["files"]), [mine.as_str()]);
    let (_, v) = bob.get("/api/library/folders").await;
    assert_eq!(v["folders"], json!([]));
    let (_, v) = bob.get("/api/downloads").await;
    assert_eq!(v["downloads"], json!([]));

    // Admins do not browse users' libraries either, but may read the bytes.
    let (s, _) = admin.get(&format!("/api/files/{file}")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, v) = admin.get("/api/library").await;
    assert_eq!(v["folders"], json!([]));
    assert_eq!(v["files"], json!([]));
    let (_, v) = admin.get("/api/downloads").await;
    assert_eq!(v["downloads"], json!([]));
    assert_eq!(
        status_of(&admin, &format!("/api/files/{file}/stream")).await,
        StatusCode::PARTIAL_CONTENT
    );

    // Alice still has everything.
    let (s, v) = alice.get(&format!("/api/library?folder={folder}")).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ids(&v["files"]), [file.as_str()]);
    let (_, v) = alice.get("/api/library/search?q=film").await;
    assert_eq!(ids(&v["files"]), [file.as_str()]);
    for path in [
        format!("/api/files/{file}"),
        format!("/api/files/{file}/subtitles"),
        format!("/api/uploads/{upload}"),
    ] {
        let (s, v) = alice.get(&path).await;
        assert_eq!(s, StatusCode::OK, "{path}: {v}");
    }
    for path in [
        format!("/api/files/{file}/stream"),
        format!("/api/files/{file}/download"),
    ] {
        assert_eq!(
            status_of(&alice, &path).await,
            StatusCode::PARTIAL_CONTENT,
            "{path}"
        );
    }
    let (s, _) = alice.get(&format!("/api/subtitles/{sub}.vtt")).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = alice.get(&format!("/api/files/{file}/thumb")).await;
    assert_eq!(s, StatusCode::OK);
    let (_, v) = alice.get("/api/downloads").await;
    assert_eq!(ids(&v["downloads"]), [download]);
}

#[tokio::test]
async fn folders_are_per_owner_and_shared_ones_belong_to_admins() {
    let app = production().await;
    let admin = app.admin().await;
    let p = plan(&admin, "Plus", json!({})).await;
    let (alice, a_id) = signup(&app, "alice").await;
    let (bob, b_id) = signup(&app, "bob").await;
    grant(&admin, &a_id, &p).await;
    grant(&admin, &b_id, &p).await;
    for c in [&alice, &bob, &admin] {
        let (s, v) = c.post("/api/folders", json!({ "name": "Films" })).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
    }
    let (s, _) = alice.post("/api/folders", json!({ "name": "films" })).await;
    assert_eq!(s, StatusCode::CONFLICT);

    // A shared folder and file left from a private-mode database: admins only.
    let db = open_db(&app).await;
    sqlx::query(
        "INSERT INTO folders (id, parent_id, name, created_by, created_at)
         VALUES ('shared1', NULL, 'Old', NULL, 1)",
    )
    .execute(&db)
    .await
    .unwrap();
    let old = add_file(&app, &db, None, Some("shared1"), 10).await;
    let (_, v) = admin.get("/api/library").await;
    let names: Vec<&str> = v["folders"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Films", "Old"]);
    let (s, _) = admin.get(&format!("/api/files/{old}")).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = alice.get(&format!("/api/files/{old}")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = alice.get("/api/library?folder=shared1").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(
        status_of(&alice, &format!("/api/files/{old}/stream")).await,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn library_events_reach_only_the_owner() {
    let app = production().await;
    let admin = app.admin().await;
    let p = plan(&admin, "Plus", json!({})).await;
    let (alice, a_id) = signup(&app, "alice").await;
    let (bob, b_id) = signup(&app, "bob").await;
    grant(&admin, &a_id, &p).await;
    grant(&admin, &b_id, &p).await;
    let (_, v) = alice.post("/api/folders", json!({ "name": "Films" })).await;
    let folder = v["folder"]["id"].as_str().unwrap().to_owned();
    let db = open_db(&app).await;
    let file = add_file(&app, &db, Some(&a_id), Some(&folder), 10).await;

    let mut a_events = alice.events().await;
    let mut b_events = bob.events().await;
    let mut admin_events = admin.events().await;
    let t = Duration::from_secs(5);

    // Alice: a subfolder (`folder` in Films) and a deleted file (`file.removed`).
    let (s, _) = alice
        .post("/api/folders", json!({ "name": "Sub", "parentId": folder }))
        .await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, _) = alice.delete(&format!("/api/files/{file}")).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (e, v) = a_events.next(t).await;
    assert_eq!((e.as_str(), &v["parentId"]), ("folder", &json!(folder)));
    let (e, v) = a_events.next(t).await;
    assert_eq!((e.as_str(), &v["id"]), ("file.removed", &json!(file)));

    // Bob and the admin see their own root folders first: Alice's events never came.
    let (s, _) = bob.post("/api/folders", json!({ "name": "B" })).await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, _) = admin.post("/api/folders", json!({ "name": "A" })).await;
    assert_eq!(s, StatusCode::CREATED);
    for sse in [&mut b_events, &mut admin_events] {
        let (e, v) = sse.next(t).await;
        assert_eq!((e.as_str(), &v["parentId"]), ("folder", &Value::Null));
    }
}

// --------------------------------------------------------------------- rooms and files

#[tokio::test]
async fn only_own_files_can_be_queued() {
    let app = production().await;
    let admin = app.admin().await;
    let p = plan(&admin, "Plus", json!({})).await;
    let (alice, a_id) = signup(&app, "alice").await;
    let (bob, b_id) = signup(&app, "bob").await;
    grant(&admin, &a_id, &p).await;
    grant(&admin, &b_id, &p).await;
    let db = open_db(&app).await;
    let hers = add_file(&app, &db, Some(&a_id), None, 10).await;
    let his = add_file(&app, &db, Some(&b_id), None, 10).await;
    let room = alice.create_room("Night").await;
    let (mut ws, _) = bob.ws(&room).await;
    ws.send(json!({ "t": "queue.add", "fileId": hers, "id": 1 }))
        .await;
    let err = ws.recv_t("error").await;
    assert_eq!((&err["code"], &err["re"]), (&json!("not_found"), &json!(1)));
    ws.send(json!({ "t": "queue.add", "fileId": his, "id": 2 }))
        .await;
    let pb = ws.recv_t("playback").await;
    assert_eq!(pb["playback"]["media"]["ref"], json!(his));
}

#[tokio::test]
async fn bytes_are_served_on_room_ground_while_connected() {
    let app = production().await;
    let admin = app.admin().await;
    let p = plan(&admin, "Plus", json!({})).await;
    let (alice, a_id) = signup(&app, "alice").await;
    let (carol, c_id) = signup(&app, "carol").await;
    grant(&admin, &a_id, &p).await;
    grant(&admin, &c_id, &p).await;
    let db = open_db(&app).await;
    let first = add_file(&app, &db, Some(&a_id), None, 100).await;
    let second = add_file(&app, &db, Some(&a_id), None, 100).await;
    let sub = add_subtitle(&app, &db, &second).await;
    let stream = |f: &str| format!("/api/files/{f}/stream");

    // A stranger: nothing.
    assert_eq!(
        status_of(&carol, &stream(&first)).await,
        StatusCode::NOT_FOUND
    );

    let room = alice.create_room("Night").await;
    let (mut a_ws, _) = alice.ws(&room).await;
    a_ws.send(json!({ "t": "queue.add", "fileId": first }))
        .await;
    a_ws.recv_t("playback").await;
    a_ws.send(json!({ "t": "queue.add", "fileId": second }))
        .await;
    let q = a_ws.recv_t("queue").await;
    let item = q["queue"][0]["id"].as_str().unwrap().to_owned();

    // Connected: the playing and the queued file, their thumbnails and subtitles.
    let (mut c_ws, _) = carol.ws(&room).await;
    wait_status(&carol, &stream(&first), StatusCode::PARTIAL_CONTENT).await;
    wait_status(&carol, &stream(&second), StatusCode::PARTIAL_CONTENT).await;
    let (s, _) = carol.get(&format!("/api/files/{second}/thumb")).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = carol.get(&format!("/api/subtitles/{sub}.vtt")).await;
    assert_eq!(s, StatusCode::OK);
    // Never as an attachment on this ground, and never the library views.
    let (s, _) = carol.get(&format!("/api/files/{first}/download")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = carol.get(&format!("/api/files/{first}")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // The queued file leaves the room.
    a_ws.send(json!({ "t": "queue.remove", "itemId": item }))
        .await;
    wait_status(&carol, &stream(&second), StatusCode::NOT_FOUND).await;
    let (s, _) = carol.get(&format!("/api/subtitles/{sub}.vtt")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(
        status_of(&carol, &stream(&first)).await,
        StatusCode::PARTIAL_CONTENT
    );

    // Carol disconnects.
    c_ws.stream.close(None).await.unwrap();
    drop(c_ws);
    wait_status(&carol, &stream(&first), StatusCode::NOT_FOUND).await;

    // Back again, then the film is stopped.
    let (_c_ws, _) = carol.ws(&room).await;
    wait_status(&carol, &stream(&first), StatusCode::PARTIAL_CONTENT).await;
    a_ws.send(json!({ "t": "stop" })).await;
    wait_status(&carol, &stream(&first), StatusCode::NOT_FOUND).await;
}

#[tokio::test]
async fn private_mode_serves_any_account() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (user, _) = app.user(&admin, "sam", json!({})).await;
    let admin_id = admin.get("/api/auth/me").await.1["user"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let db = open_db(&app).await;
    let file = add_file(&app, &db, Some(&admin_id), None, 100).await;
    for path in [
        format!("/api/files/{file}/stream"),
        format!("/api/files/{file}/download"),
    ] {
        assert_eq!(
            status_of(&user, &path).await,
            StatusCode::PARTIAL_CONTENT,
            "{path}"
        );
    }
    let (s, v) = user.get(&format!("/api/files/{file}")).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (_, v) = user.get("/api/library").await;
    assert_eq!(ids(&v["files"]), [file]);
}

// --------------------------------------------------------------------- storage quota

#[tokio::test]
async fn uploads_respect_the_storage_quota() {
    let app = production().await;
    let admin = app.admin().await;
    let p = plan(&admin, "Tiny", json!({ "storageMb": 1 })).await;
    let (sam, id) = signup(&app, "sam").await;
    grant(&admin, &id, &p).await;
    const MB: i64 = 1024 * 1024;
    let upload = |size: i64| json!({ "name": "a.mp4", "size": size });

    let (s, v) = sam.post("/api/uploads", upload(MB + 1)).await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE, "{v}");
    assert_eq!(v["error"]["code"], "quota_exceeded");

    // Open uploads count.
    let (s, v) = sam.post("/api/uploads", upload(600_000)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let (s, v) = sam.post("/api/uploads", upload(600_000)).await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE, "{v}");
    assert_eq!(v["error"]["code"], "quota_exceeded");
    let a: Value = sam.get("/api/account").await.1;
    assert_eq!(a["usage"]["storageBytes"], 600_000);

    // The per-file cap is what is left: exactly that fits, a byte more does not.
    let db = open_db(&app).await;
    add_file(&app, &db, Some(&id), None, 400_000).await;
    let left = MB - 1_000_000;
    let (s, v) = sam.post("/api/uploads", upload(left + 1)).await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE, "{v}");
    assert_eq!(v["error"]["code"], "quota_exceeded");
    let (s, v) = sam.post("/api/uploads", upload(left)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");

    // Without storage in the plan, nothing at all.
    let streaming = plan(&admin, "Stream", json!({ "storageMb": 0 })).await;
    grant(&admin, &id, &streaming).await;
    let (s, _) = sam.post("/api/uploads", upload(1)).await;
    assert_eq!(s, StatusCode::PAYMENT_REQUIRED);
}

#[tokio::test]
async fn downloads_respect_the_quota_and_the_job_limit() {
    let app = production_with(&[
        ("SAMEFRAME_YTDLP_BIN", "/bin/true"),
        ("SAMEFRAME_ALLOW_PRIVATE_DOWNLOADS", "true"),
    ])
    .await;
    let admin = app.admin().await;
    let p = plan(&admin, "Tiny", json!({ "storageMb": 1 })).await;
    let (sam, id) = signup(&app, "sam").await;
    grant(&admin, &id, &p).await;
    let job = json!({ "url": "http://127.0.0.1/v", "hold": true });

    let (s, v) = sam.post("/api/downloads", job.clone()).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let first = v["download"]["id"].as_str().unwrap().to_owned();
    let (s, v) = sam.post("/api/downloads", job.clone()).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let (s, v) = sam.post("/api/downloads", job.clone()).await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    // A finished one makes room again.
    let (s, _) = sam.delete(&format!("/api/downloads/{first}")).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, v) = sam.post("/api/downloads", job.clone()).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    // Admins are not limited.
    for _ in 0..3 {
        let (s, v) = admin.post("/api/downloads", job.clone()).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
    }

    // A full storage refuses new jobs.
    let db = open_db(&app).await;
    add_file(&app, &db, Some(&id), None, 1024 * 1024).await;
    let (s, v) = sam.post("/api/downloads", job.clone()).await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE, "{v}");
    assert_eq!(v["error"]["code"], "quota_exceeded");
}

#[tokio::test]
async fn a_download_that_outgrows_the_storage_fails() {
    if !common::media::media_tests_enabled("a_download_that_outgrows_the_storage_fails") {
        return;
    }
    let fixtures = tempfile::tempdir().unwrap();
    let video = common::media::mkv(fixtures.path());
    let audio = common::media::m4a(fixtures.path());
    let fake = common::media::fake_ytdlp(fixtures.path(), &video, &audio);
    let fake = fake.to_str().unwrap().to_owned();
    let app = production_with(&[
        ("SAMEFRAME_YTDLP_BIN", fake.as_str()),
        ("SAMEFRAME_ALLOW_PRIVATE_DOWNLOADS", "true"),
    ])
    .await;
    let admin = app.admin().await;
    let p = plan(&admin, "Tiny", json!({ "storageMb": 1 })).await;
    let (sam, id) = signup(&app, "sam").await;
    grant(&admin, &id, &p).await;
    // 1 KB left: less than the sample video.
    let db = open_db(&app).await;
    add_file(&app, &db, Some(&id), None, 1024 * 1024 - 1024).await;
    let (s, v) = sam
        .post("/api/downloads", json!({ "url": "http://127.0.0.1/v" }))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let job = v["download"]["id"].as_str().unwrap().to_owned();
    let v = common::wait_json(&sam, "/api/downloads", Duration::from_secs(20), |v| {
        v["downloads"][0]["status"] == "failed"
    })
    .await;
    assert_eq!(v["downloads"][0]["id"], json!(job));
    assert_eq!(
        v["downloads"][0]["error"],
        "This download does not fit in your storage."
    );
    let (_, lib) = sam.get("/api/library").await;
    assert_eq!(lib["files"].as_array().unwrap().len(), 1);
}

// --------------------------------------------------------------------- rooms

#[tokio::test]
async fn room_limit_listing_and_public_link_switch() {
    let app = production().await;
    let admin = app.admin().await;
    let p = plan(&admin, "One", json!({ "maxRooms": 1 })).await;
    let (alice, a_id) = signup(&app, "alice").await;
    let (bob, b_id) = signup(&app, "bob").await;
    grant(&admin, &a_id, &p).await;
    grant(&admin, &b_id, &p).await;

    let (s, v) = alice
        .post(
            "/api/rooms",
            json!({ "name": "Night", "settings": { "listed": true } }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let r = &v["room"];
    let room = r["id"].as_str().unwrap().to_owned();
    assert_eq!(r["settings"]["listed"], false);
    assert_eq!(r["settings"]["guestAccess"], false);
    assert_eq!(r["capacity"], 4);
    assert_eq!(r["demo"], false);
    assert_eq!(r["suspended"], false);
    assert_eq!(r["calls"], true);
    assert_eq!(r["guestLink"], Value::Null);

    let (s, v) = alice.post("/api/rooms", json!({ "name": "Two" })).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    assert_eq!(v["error"]["code"], "limit_reached");

    let (s, v) = alice
        .patch(
            &format!("/api/rooms/{room}"),
            json!({ "settings": { "listed": true } }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["room"]["settings"]["listed"], false);
    let (s, v) = alice
        .patch(
            &format!("/api/rooms/{room}"),
            json!({ "settings": { "guestAccess": true } }),
        )
        .await;
    assert_eq!(s, StatusCode::PAYMENT_REQUIRED, "{v}");
    assert_eq!(v["error"]["code"], "plan_required");
    let (s, _) = alice
        .post(
            "/api/rooms",
            json!({ "name": "X", "settings": { "guestAccess": true } }),
        )
        .await;
    assert_eq!(s, StatusCode::PAYMENT_REQUIRED);

    // Even a room listed in the database is not listed; a visitor finds it under recent.
    let db = open_db(&app).await;
    sqlx::query("UPDATE rooms SET listed = 1 WHERE id = ?")
        .bind(&room)
        .execute(&db)
        .await
        .unwrap();
    let (_, v) = bob.get("/api/rooms").await;
    assert_eq!(v["listed"], json!([]));
    assert_eq!(v["recent"], json!([]));
    let (mut ws, hello) = bob.ws(&room).await;
    assert_eq!(hello["room"]["settings"]["listed"], false);
    ws.barrier(1).await;
    // The membership row is written by the room's persistence task.
    let v = common::wait_json(&bob, "/api/rooms", Duration::from_secs(5), |v| {
        v["recent"].as_array().is_some_and(|a| !a.is_empty())
    })
    .await;
    assert_eq!(v["listed"], json!([]));
    assert_eq!(ids(&v["recent"]), [room.as_str()]);
    assert_eq!(v["recent"][0]["settings"]["listed"], false);

    // Through the socket: `listed` stays off, the public link cannot be switched on.
    let (mut a_ws, _) = alice.ws(&room).await;
    a_ws.send(json!({ "t": "room.update", "settings": { "guestAccess": true }, "id": 5 }))
        .await;
    let err = a_ws.recv_t("error").await;
    assert_eq!((&err["code"], &err["re"]), (&json!("forbidden"), &json!(5)));
    a_ws.send(json!({ "t": "room.update", "settings": { "listed": true } }))
        .await;
    let msg = a_ws.recv_t("room").await;
    assert_eq!(msg["room"]["settings"]["listed"], false);
}

#[tokio::test]
async fn rooms_are_suspended_when_the_plan_ends() {
    let app = production().await;
    let admin = app.admin().await;
    let p = plan(&admin, "Plus", json!({})).await;
    let (alice, a_id) = signup(&app, "alice").await;
    let (bob, b_id) = signup(&app, "bob").await;
    grant(&admin, &a_id, &p).await;
    grant(&admin, &b_id, &p).await;
    let room = alice.create_room("Night").await;

    let db = open_db(&app).await;
    sqlx::query("UPDATE subscriptions SET expires_at = ? WHERE user_id = ?")
        .bind(now_ms() - 1)
        .bind(&a_id)
        .execute(&db)
        .await
        .unwrap();
    let (_, v) = bob.get(&format!("/api/rooms/{room}")).await;
    assert_eq!(v["room"]["suspended"], true);
    let (_, v) = alice.get("/api/rooms").await;
    assert_eq!(v["mine"][0]["suspended"], true);
    assert_eq!(alice.ws_refused(&room, true).await, 402);
    assert_eq!(bob.ws_refused(&room, true).await, 402);
    // Admins may enter.
    let (_ws, _) = admin.ws(&room).await;

    // Buying a plan lifts it.
    grant(&admin, &a_id, &p).await;
    let (_, v) = bob.get(&format!("/api/rooms/{room}")).await;
    assert_eq!(v["room"]["suspended"], false);
    let (_a, _) = alice.ws(&room).await;
    let (_b, _) = bob.ws(&room).await;
}

#[tokio::test]
async fn seats_count_people_not_tabs() {
    let app = production().await;
    let admin = app.admin().await;
    let two = plan(&admin, "Two", json!({ "maxViewers": 2 })).await;
    let four = plan(&admin, "Four", json!({ "maxViewers": 4 })).await;
    let (alice, a_id) = signup(&app, "alice").await;
    let (bob, _) = signup(&app, "bob").await;
    let (carol, _) = signup(&app, "carol").await;
    let (dave, _) = signup(&app, "dave").await;
    grant(&admin, &a_id, &two).await;
    let room = alice.create_room("Night").await;
    let full = |v: &Value| v["full"].as_bool().unwrap();

    // Bob and Carol fill both seats; the owner is not here yet.
    let (_b1, _) = bob.ws(&room).await;
    let (_c1, _) = carol.ws(&room).await;
    let (_, v) = dave.get(&format!("/api/rooms/{room}")).await;
    assert!(full(&v), "{v}");
    assert_eq!(v["room"]["capacity"], 2);
    assert_eq!(dave.ws_refused(&room, true).await, 403);
    // A second tab of somebody present takes no seat.
    let (_, v) = bob.get(&format!("/api/rooms/{room}")).await;
    assert!(!full(&v));
    let (_b2, _) = bob.ws(&room).await;
    // The owner and admins always get in; admins take no seat.
    let (_, v) = alice.get(&format!("/api/rooms/{room}")).await;
    assert!(!full(&v));
    let (_a1, _) = alice.ws(&room).await;
    let (_admin, _) = admin.ws(&room).await;
    assert_eq!(dave.ws_refused(&room, true).await, 403);

    // The owner's plan grows while the room is live: the next join sees it.
    grant(&admin, &a_id, &four).await;
    let (_, v) = dave.get(&format!("/api/rooms/{room}")).await;
    assert_eq!(v["room"]["capacity"], 4);
    assert!(!full(&v));
    let (_d1, _) = dave.ws(&room).await;
    // Alice, Bob, Carol and Dave: nobody else fits.
    let (eve, _) = signup(&app, "eve").await;
    assert_eq!(eve.ws_refused(&room, true).await, 403);
}

#[tokio::test]
async fn calls_follow_the_owners_plan() {
    let app = production().await;
    let admin = app.admin().await;
    let silent = plan(&admin, "Silent", json!({ "calls": false })).await;
    let talk = plan(&admin, "Talk", json!({ "calls": true })).await;
    let (alice, a_id) = signup(&app, "alice").await;
    let (bob, _) = signup(&app, "bob").await;
    grant(&admin, &a_id, &silent).await;
    let room = alice.create_room("Night").await;
    let (_, v) = bob.get(&format!("/api/rooms/{room}")).await;
    assert_eq!(v["room"]["calls"], false);

    let (mut a_ws, hello) = alice.ws(&room).await;
    assert_eq!(hello["self"]["perms"]["call"], false);
    let (mut b_ws, hello) = bob.ws(&room).await;
    assert_eq!(hello["self"]["perms"]["call"], false);
    for ws in [&mut a_ws, &mut b_ws] {
        ws.send(json!({ "t": "rtc.join", "audio": true, "video": false, "id": 3 }))
            .await;
        let err = ws.recv_t("error").await;
        assert_eq!((&err["code"], &err["re"]), (&json!("forbidden"), &json!(3)));
    }

    // A plan with calls: the next join brings it to the live room.
    grant(&admin, &a_id, &talk).await;
    let (_, v) = bob.get(&format!("/api/rooms/{room}")).await;
    assert_eq!(v["room"]["calls"], true);
    let (_b2, hello) = bob.ws(&room).await;
    assert_eq!(hello["self"]["perms"]["call"], true);
    let me = a_ws
        .recv_until(|m| m["t"] == "self" && m["self"]["perms"]["call"] == true)
        .await;
    assert_eq!(me["self"]["role"], "owner");
    a_ws.send(json!({ "t": "rtc.join", "audio": true, "video": false }))
        .await;
    a_ws.recv_t("rtc.joined").await;
}

// --------------------------------------------------------------------- accounts

#[tokio::test]
async fn deleting_an_account_takes_its_files_and_rooms() {
    let app = production().await;
    let admin = app.admin().await;
    let p = plan(&admin, "Plus", json!({})).await;
    let (sam, id) = signup(&app, "sam").await;
    grant(&admin, &id, &p).await;
    let (_, v) = sam.post("/api/folders", json!({ "name": "Films" })).await;
    let folder = v["folder"]["id"].as_str().unwrap().to_owned();
    let db = open_db(&app).await;
    let in_folder = add_file(&app, &db, Some(&id), Some(&folder), 10).await;
    let at_root = add_file(&app, &db, Some(&id), None, 10).await;
    let room = sam.create_room("Night").await;

    let (s, v) = sam
        .post(
            "/api/account/delete",
            json!({ "password": "wrong-password" }),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
    assert_eq!(v["error"]["code"], "wrong_password");

    let (s, v, h) = sam
        .send(
            Method::POST,
            "/api/account/delete",
            Some(json!({ "password": "password-123" })),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    assert!(h[SET_COOKIE].to_str().unwrap().contains("Max-Age=0"));
    for f in [&in_folder, &at_root] {
        assert!(!blob_of(&app, f).exists(), "{f} still on disk");
    }
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM files")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(left, 0);
    let folders: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM folders")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(folders, 0);
    let (s, _) = admin.get(&format!("/api/rooms/{room}")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = sam.get("/api/auth/me").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let mut again = app.client();
    let (s, _) = again.try_login("sam", "password-123").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    // The last admin cannot leave.
    let (s, v) = admin
        .post(
            "/api/account/delete",
            json!({ "password": common::ADMIN_PASSWORD }),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");

    // An admin deleting a user removes their files too (production mode).
    let (kim, kim_id) = signup(&app, "kim").await;
    drop(kim);
    let theirs = add_file(&app, &db, Some(&kim_id), None, 10).await;
    let (s, _) = admin.delete(&format!("/api/admin/users/{kim_id}")).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert!(!blob_of(&app, &theirs).exists());
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM files")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn private_mode_keeps_a_deleted_users_files() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (_, id) = app.user(&admin, "sam", json!({})).await;
    let db = open_db(&app).await;
    let file = add_file(&app, &db, Some(&id), None, 10).await;
    let (s, _) = admin.delete(&format!("/api/admin/users/{id}")).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert!(blob_of(&app, &file).exists());
    let (s, v) = admin.get(&format!("/api/files/{file}")).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["file"]["owner"], Value::Null);
}

#[tokio::test]
async fn changing_the_email_address() {
    let app = production().await;
    let admin = app.admin().await;
    let (sam, id) = signup(&app, "sam").await;
    let (_kim, kim_id) = signup(&app, "kim").await;

    let (s, v) = sam
        .patch("/api/auth/me", json!({ "email": "new@example.com" }))
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
    assert_eq!(v["error"]["code"], "wrong_password");
    let (s, v) = sam
        .patch(
            "/api/auth/me",
            json!({ "email": "new@example.com", "password": "nope-nope" }),
        )
        .await;
    assert_eq!(v["error"]["code"], "wrong_password", "{s}");
    let (s, _) = sam
        .patch(
            "/api/auth/me",
            json!({ "email": "not an address", "password": "password-123" }),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, v) = sam
        .patch(
            "/api/auth/me",
            json!({ "email": "KIM@example.com", "password": "password-123" }),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    let (s, _) = sam
        .patch(
            "/api/auth/me",
            json!({ "email": null, "password": "password-123" }),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, v) = sam
        .patch(
            "/api/auth/me",
            json!({ "email": "new@example.com", "password": "password-123" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["user"]["email"], "new@example.com");
    let mut c = app.client();
    c.login("new@example.com", "password-123").await;

    // Admins.
    let (s, v) = admin
        .patch(
            &format!("/api/admin/users/{id}"),
            json!({ "email": "kim@example.com" }),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    let (s, _) = admin
        .patch(&format!("/api/admin/users/{id}"), json!({ "email": null }))
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, v) = admin
        .patch(
            &format!("/api/admin/users/{kim_id}"),
            json!({ "email": "kim2@example.com" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["user"]["email"], "kim2@example.com");
    assert!(v["user"].get("storageBytes").is_some());

    // Private mode: `null` clears it.
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (user, uid) = app
        .user(&admin, "lee", json!({ "email": "lee@example.com" }))
        .await;
    let (s, v) = admin
        .patch(&format!("/api/admin/users/{uid}"), json!({ "email": null }))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["user"]["email"], Value::Null);
    let (s, v) = user
        .patch(
            "/api/auth/me",
            json!({ "email": "lee@example.com", "password": "password-123" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["user"]["email"], "lee@example.com");
}
