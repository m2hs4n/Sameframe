//! Server-side downloads with a fake `yt-dlp` (see `common::media::fake_ytdlp`).

mod common;

use std::time::Duration;

use common::media::{self, media_tests_enabled};
use common::{Client, TestApp};
use reqwest::StatusCode;
use serde_json::{Value, json};
use tempfile::TempDir;

const TIMEOUT: Duration = Duration::from_secs(30);

struct Setup {
    app: TestApp,
    admin: Client,
    user: Client,
    _fixtures: TempDir,
}

async fn setup(extra: &[(&str, &str)]) -> Setup {
    let fixtures = tempfile::tempdir().unwrap();
    let video = media::mp4_moov_at_end(fixtures.path());
    let audio = media::m4a(fixtures.path());
    let fake = media::fake_ytdlp(fixtures.path(), &video, &audio);
    let fake = fake.to_str().unwrap().to_owned();
    let mut env = vec![
        ("SAMEFRAME_YTDLP_BIN", fake.as_str()),
        ("SAMEFRAME_ALLOW_PRIVATE_DOWNLOADS", "true"),
    ];
    env.extend_from_slice(extra);
    let app = common::spawn_with_env(&env).await;
    let admin = app.admin().await;
    let (user, _) = app
        .user(
            &admin,
            "downloader",
            json!({ "canDownload": true, "canUpload": true }),
        )
        .await;
    Setup {
        app,
        admin,
        user,
        _fixtures: fixtures,
    }
}

async fn create(c: &Client, body: Value) -> Value {
    let (s, v) = c.post("/api/downloads", body).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    v["download"].clone()
}

async fn wait_status(c: &Client, id: &str, status: &str) -> Value {
    let v = common::wait_json(c, "/api/downloads", TIMEOUT, |v| {
        v["downloads"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["id"] == id && d["status"] == status)
    })
    .await;
    v["downloads"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["id"] == id)
        .unwrap()
        .clone()
}

#[tokio::test]
async fn download_lifecycle() {
    if !media_tests_enabled("download_lifecycle") {
        return;
    }
    let Setup {
        app,
        admin,
        user,
        _fixtures,
    } = setup(&[]).await;
    let (nobody, _) = app.user(&admin, "nobody", json!({})).await;
    let (s, _) = nobody.get("/api/downloads").await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = nobody
        .post(
            "/api/downloads",
            json!({ "url": "https://v.example/a", "folderId": null }),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Probe.
    let (s, v) = user
        .post(
            "/api/downloads/probe",
            json!({ "url": "https://v.example/video" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        v,
        json!({ "title": "Fake: Video/Title", "thumbnail": "https://img.example/t.jpg",
                "duration": 2.0, "isVideo": true, "extractor": "Fake" })
    );
    let (_, v) = user
        .post(
            "/api/downloads/probe",
            json!({ "url": "https://v.example/audio" }),
        )
        .await;
    assert_eq!(v["isVideo"], false);
    let (s, v) = user
        .post(
            "/api/downloads/probe",
            json!({ "url": "https://v.example/unsupported" }),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("Unsupported URL"),
        "{v}"
    );
    let (s, _) = user
        .post(
            "/api/downloads",
            json!({ "url": "ftp://v.example/x", "folderId": null }),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = user
        .post(
            "/api/downloads",
            json!({ "url": "https://v.example/x", "folderId": null, "quality": "999" }),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // A full run, watched over SSE.
    let (s, v) = user
        .post(
            "/api/folders",
            json!({ "name": "Downloads", "parentId": null }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED);
    let folder = v["folder"]["id"].as_str().unwrap().to_owned();
    let mut events = user.events().await;
    let mut others = nobody.events().await;
    let job = create(
        &user,
        json!({ "url": "https://v.example/video", "folderId": folder, "quality": "720" }),
    )
    .await;
    assert_eq!(job["status"], "queued");
    assert_eq!(job["quality"], "720");
    assert_eq!(job["createdBy"]["name"], "downloader");
    let id = job["id"].as_str().unwrap().to_owned();

    let mut statuses: Vec<String> = Vec::new();
    let mut last = Value::Null;
    while last["status"] != "completed" && last["status"] != "failed" {
        let (_, v) = events
            .until(TIMEOUT, |e, v| e == "download" && v["id"] == id.as_str())
            .await;
        let st = v["status"].as_str().unwrap().to_owned();
        if statuses.last() != Some(&st) {
            statuses.push(st);
        }
        last = v;
    }
    assert_eq!(
        statuses,
        [
            "queued",
            "probing",
            "downloading",
            "processing",
            "completed"
        ],
        "{last}"
    );
    assert_eq!(last["progress"], 1.0);
    assert_eq!(last["title"], "Fake: Video/Title");
    assert_eq!(last["thumbnail"], "https://img.example/t.jpg");
    assert!(last["finishedAt"].is_number() && last["startedAt"].is_number());
    let file_id = last["fileId"].as_str().unwrap().to_owned();

    let (_, v) = user.get(&format!("/api/files/{file_id}")).await;
    let f = &v["file"];
    assert_eq!(f["status"], "ready", "{f}");
    assert_eq!(f["name"], "Fake: Video Title.mp4");
    assert_eq!(f["folderId"], folder.as_str());
    assert_eq!(f["source"], "download");
    assert_eq!(f["sourceUrl"], "https://v.example/video");
    assert_eq!(f["owner"]["name"], "downloader");
    // The job's work directory is gone.
    assert!(!app.data.join("tmp").join(format!("dl-{id}")).exists());

    // Download events are private to the creator (and admins); file events are public.
    let (e, v) = others.until(TIMEOUT, |e, _| e != "folder").await;
    assert_eq!(e, "file", "{v}");

    // Visibility.
    let (_, v) = admin.get("/api/downloads").await;
    assert_eq!(v["downloads"].as_array().unwrap().len(), 1);
    let (other, _) = app
        .user(&admin, "other", json!({ "canDownload": true }))
        .await;
    let (_, v) = other.get("/api/downloads").await;
    assert_eq!(v["downloads"], json!([]));
    let (s, _) = other
        .post(&format!("/api/downloads/{id}/retry"), json!({}))
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Finished jobs cannot be restarted; their record can be removed (not the file).
    let (s, _) = user
        .post(&format!("/api/downloads/{id}/retry"), json!({}))
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _) = user
        .post(&format!("/api/downloads/{id}/cancel"), json!({}))
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _) = user.delete(&format!("/api/downloads/{id}")).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, v) = events.until(TIMEOUT, |e, _| e == "download.removed").await;
    assert_eq!(v, json!({ "id": id }));
    let (s, _) = user.get(&format!("/api/files/{file_id}")).await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn hold_schedule_cancel_retry() {
    if !media_tests_enabled("hold_schedule_cancel_retry") {
        return;
    }
    let Setup {
        app,
        user,
        _fixtures,
        ..
    } = setup(&[]).await;

    // Held until started by hand.
    let held = create(
        &user,
        json!({ "url": "https://v.example/held", "folderId": null, "hold": true }),
    )
    .await;
    assert_eq!(held["status"], "held");
    let hid = held["id"].as_str().unwrap().to_owned();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let (_, v) = user.get("/api/downloads").await;
    assert_eq!(v["downloads"][0]["status"], "held");
    let (s, v) = user
        .post(&format!("/api/downloads/{hid}/start"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["download"]["status"], "queued");
    wait_status(&user, &hid, "completed").await;
    let (s, _) = user
        .post(&format!("/api/downloads/{hid}/start"), json!({}))
        .await;
    assert_eq!(s, StatusCode::CONFLICT);

    // Scheduled: starts by itself at `startAt`.
    let (_, me) = user.get("/api/auth/me").await;
    assert!(me["user"]["id"].is_string());
    let start_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
        + 1500;
    let sched = create(
        &user,
        json!({ "url": "https://v.example/later", "folderId": null, "startAt": start_at }),
    )
    .await;
    assert_eq!(sched["status"], "scheduled");
    assert_eq!(sched["startAt"], start_at);
    let sid = sched["id"].as_str().unwrap().to_owned();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (_, v) = user.get("/api/downloads").await;
    let s0 = v["downloads"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["id"] == sid.as_str())
        .unwrap()["status"]
        .clone();
    assert_eq!(s0, "scheduled");
    let done = wait_status(&user, &sid, "completed").await;
    assert!(done["startedAt"].as_i64().unwrap() >= start_at);

    // A past `startAt` just queues.
    let past = create(
        &user,
        json!({ "url": "https://v.example/past", "folderId": null, "startAt": 1 }),
    )
    .await;
    assert_eq!(past["status"], "queued");

    // Cancel a running download: the process dies and its partial files go away.
    let slow = create(
        &user,
        json!({ "url": "https://v.example/slow", "folderId": null }),
    )
    .await;
    let id = slow["id"].as_str().unwrap().to_owned();
    let running = wait_status(&user, &id, "downloading").await;
    assert!(running["progress"].as_f64().unwrap() < 1.0);
    assert!(running["speed"].is_number());
    let dir = app.data.join("tmp").join(format!("dl-{id}"));
    assert!(dir.exists());
    let (s, v) = user
        .post(&format!("/api/downloads/{id}/cancel"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["download"]["status"], "cancelled");
    let deadline = std::time::Instant::now() + TIMEOUT;
    while dir.exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "partial files not removed"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // It stays cancelled.
    tokio::time::sleep(Duration::from_millis(700)).await;
    let (_, v) = user.get("/api/downloads").await;
    let job = v["downloads"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["id"] == id.as_str())
        .unwrap()
        .clone();
    assert_eq!(job["status"], "cancelled");

    // Retry → queued → running again; cancel and remove.
    let (s, v) = user
        .post(&format!("/api/downloads/{id}/retry"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["download"]["status"], "queued");
    assert_eq!(v["download"]["progress"], 0.0);
    wait_status(&user, &id, "downloading").await;
    let (s, _) = user.delete(&format!("/api/downloads/{id}")).await;
    assert_eq!(s, StatusCode::CONFLICT, "active jobs cannot be removed");
    let (s, _) = user
        .post(&format!("/api/downloads/{id}/cancel"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = user.delete(&format!("/api/downloads/{id}")).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn rejects_non_video() {
    if !media_tests_enabled("rejects_non_video") {
        return;
    }
    let Setup {
        app,
        user,
        _fixtures,
        ..
    } = setup(&[]).await;

    // The probe says audio: refused before downloading.
    let job = create(
        &user,
        json!({ "url": "https://v.example/audio", "folderId": null }),
    )
    .await;
    let failed = wait_status(&user, job["id"].as_str().unwrap(), "failed").await;
    assert_eq!(failed["error"], "This link is not a video.");

    // The probe lies; ffprobe catches it and nothing reaches the library.
    let job = create(
        &user,
        json!({ "url": "https://v.example/notvideo", "folderId": null }),
    )
    .await;
    let failed = wait_status(&user, job["id"].as_str().unwrap(), "failed").await;
    assert_eq!(failed["error"], "The downloaded file is not a video.");
    assert_eq!(failed["fileId"], Value::Null);
    let (_, v) = user.get("/api/library").await;
    assert_eq!(v["files"], json!([]));
    let leftovers = std::fs::read_dir(app.data.join("media"))
        .map(|d| d.count())
        .unwrap_or(0);
    assert_eq!(leftovers, 0);

    // Unsupported links fail with yt-dlp's reason; retry is possible.
    let job = create(
        &user,
        json!({ "url": "https://v.example/unsupported", "folderId": null }),
    )
    .await;
    let id = job["id"].as_str().unwrap();
    let failed = wait_status(&user, id, "failed").await;
    assert!(
        failed["error"]
            .as_str()
            .unwrap()
            .starts_with("Unsupported URL")
    );
    let (s, v) = user
        .post(&format!("/api/downloads/{id}/retry"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["download"]["error"], Value::Null);
    wait_status(&user, id, "failed").await;
}

#[tokio::test]
async fn refuses_private_addresses_and_missing_ytdlp() {
    let app = common::spawn_with_env(&[("SAMEFRAME_YTDLP_BIN", "/bin/true")]).await;
    let admin = app.admin().await;
    for url in [
        "http://127.0.0.1/video",
        "http://localhost:8080/video",
        "http://[::1]/video",
        "http://10.0.0.5/video",
        "http://169.254.169.254/latest",
    ] {
        let (s, v) = admin
            .post("/api/downloads", json!({ "url": url, "folderId": null }))
            .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{url}");
        assert_eq!(
            v["error"]["message"], "Links to local or private network addresses are not allowed.",
            "{url}"
        );
        let (s, _) = admin
            .post("/api/downloads/probe", json!({ "url": url }))
            .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
    }

    let app = common::spawn_with_env(&[("SAMEFRAME_YTDLP_BIN", "/nonexistent/yt-dlp")]).await;
    let admin = app.admin().await;
    for (path, body) in [
        (
            "/api/downloads",
            json!({ "url": "https://v.example/x", "folderId": null }),
        ),
        (
            "/api/downloads/probe",
            json!({ "url": "https://v.example/x" }),
        ),
    ] {
        let (s, v) = admin.post(path, body).await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert_eq!(
            v["error"]["message"],
            "yt-dlp is not installed on this server."
        );
    }
    let (s, v) = admin.get("/api/downloads").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["downloads"], json!([]));
    let (_, v) = admin.get("/api/admin/stats").await;
    assert_eq!(v["ytdlpVersion"], Value::Null);
}

#[tokio::test]
async fn refuses_downloads_below_the_free_space_floor() {
    // A floor no disk can satisfy.
    let app = common::spawn_with_env(&[
        ("SAMEFRAME_YTDLP_BIN", "/bin/true"),
        ("SAMEFRAME_MIN_FREE_MB", "1000000000000"),
    ])
    .await;
    let admin = app.admin().await;
    let (s, v) = admin
        .post(
            "/api/downloads",
            json!({ "url": "https://8.8.8.8/video", "folderId": null }),
        )
        .await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE, "{v}");
    assert_eq!(v["error"]["code"], "too_large");
    assert_eq!(
        v["error"]["message"],
        "The server is running out of disk space."
    );

    // A job that got in earlier (here: written straight to the database) fails when the
    // worker picks it up, before yt-dlp runs.
    let me = admin.get("/api/auth/me").await.1["user"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let db = sameframe_server::db::connect(&app.data.join("sameframe.db"))
        .await
        .unwrap();
    let job = sameframe_server::db::downloads::NewDownload {
        id: "job1",
        url: "https://8.8.8.8/video",
        folder_id: None,
        quality: "720",
        status: "held",
        start_at: None,
        created_by: &me,
        subtitles: true,
    };
    sameframe_server::db::downloads::insert(&db, &job, 1, None)
        .await
        .unwrap();
    db.close().await;
    let (s, v) = admin.post("/api/downloads/job1/start", json!({})).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let d = wait_status(&admin, "job1", "failed").await;
    assert_eq!(d["error"], "The server is running out of disk space.");
}

#[tokio::test]
async fn downloads_fetch_subtitles_as_tracks() {
    if !media_tests_enabled("downloads_fetch_subtitles_as_tracks") {
        return;
    }
    let Setup {
        app: _app,
        user,
        _fixtures,
        ..
    } = setup(&[]).await;

    // The site's subtitles become `download` tracks; files that cannot be read are skipped.
    let job = create(
        &user,
        json!({ "url": "https://v.example/subs", "folderId": null }),
    )
    .await;
    assert_eq!(job["subtitles"], true);
    let done = wait_status(&user, job["id"].as_str().unwrap(), "completed").await;
    let file = user
        .get(&format!("/api/files/{}", done["fileId"].as_str().unwrap()))
        .await
        .1["file"]
        .clone();
    let subs = file["subtitles"].as_array().unwrap();
    assert_eq!(subs.len(), 2, "{file}");
    assert_eq!(
        (&subs[0]["language"], &subs[0]["label"], &subs[0]["origin"]),
        (&json!("en-US"), &json!("English"), &json!("download"))
    );
    assert_eq!(subs[1]["language"], "fa");
    let (s, _, body) = user
        .raw(
            reqwest::Method::GET,
            subs[1]["url"].as_str().unwrap(),
            &[],
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert!(String::from_utf8(body).unwrap().contains("سلام"));

    // A subtitle failure never fails the download: it is fetched again without them.
    let job = create(
        &user,
        json!({ "url": "https://v.example/failsubs", "folderId": null }),
    )
    .await;
    let done = wait_status(&user, job["id"].as_str().unwrap(), "completed").await;
    let file = user
        .get(&format!("/api/files/{}", done["fileId"].as_str().unwrap()))
        .await
        .1["file"]
        .clone();
    assert_eq!(file["subtitles"], json!([]));

    // Opted out: none are asked for.
    let job = create(
        &user,
        json!({ "url": "https://v.example/subs", "folderId": null, "subtitles": false }),
    )
    .await;
    assert_eq!(job["subtitles"], false);
    let done = wait_status(&user, job["id"].as_str().unwrap(), "completed").await;
    let file = user
        .get(&format!("/api/files/{}", done["fileId"].as_str().unwrap()))
        .await
        .1["file"]
        .clone();
    assert_eq!(file["subtitles"], json!([]));
}
