//! Library, uploads, processing and streaming against an in-process server.

mod common;

use std::time::Duration;

use common::media::{self, media_tests_enabled};
use common::{Client, TestApp};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

const PROCESS_TIMEOUT: Duration = Duration::from_secs(60);

/// Uploads `bytes` as `name` in two chunks; returns the completed `LibraryFile`.
async fn upload(c: &Client, name: &str, bytes: &[u8], folder: Option<&str>) -> Value {
    let (s, v) = c
        .post(
            "/api/uploads",
            json!({ "name": name, "size": bytes.len(), "folderId": folder }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let id = v["upload"]["id"].as_str().unwrap().to_owned();
    let mid = bytes.len() / 2;
    for (offset, chunk) in [(0, &bytes[..mid]), (mid, &bytes[mid..])] {
        let (s, _, body) = c
            .raw(
                Method::PATCH,
                &format!("/api/uploads/{id}?offset={offset}"),
                &[("content-type", "application/octet-stream")],
                Some(chunk.to_vec()),
            )
            .await;
        assert_eq!(s, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    }
    let (s, v) = c
        .post(&format!("/api/uploads/{id}/complete"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v["file"].clone()
}

async fn wait_processed(c: &Client, id: &str) -> Value {
    common::wait_json(c, &format!("/api/files/{id}"), PROCESS_TIMEOUT, |v| {
        v["file"]["status"] != "processing"
    })
    .await["file"]
        .clone()
}

/// `(admin, uploader with canUpload, viewer without rights, manager with canManageLibrary)`.
async fn users(app: &TestApp) -> (Client, Client, Client, Client) {
    let admin = app.admin().await;
    let (uploader, _) = app
        .user(&admin, "uploader", json!({ "canUpload": true }))
        .await;
    let (viewer, _) = app.user(&admin, "viewer", json!({})).await;
    let (manager, _) = app
        .user(&admin, "manager", json!({ "canManageLibrary": true }))
        .await;
    (admin, uploader, viewer, manager)
}

#[tokio::test]
async fn folder_permissions_and_tree() {
    let app = common::spawn().await;
    let (admin, up, viewer, manager) = users(&app).await;

    let (s, v) = viewer
        .post("/api/folders", json!({ "name": "Mine", "parentId": null }))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");

    let (s, v) = up
        .post("/api/folders", json!({ "name": "Films", "parentId": null }))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let films = v["folder"]["id"].as_str().unwrap().to_owned();
    assert_eq!(v["folder"]["createdBy"]["name"], "uploader");
    assert_eq!(v["folder"]["parentId"], Value::Null);

    // Sibling names are unique (case-insensitively), also at the root.
    let (s, _) = up
        .post("/api/folders", json!({ "name": "films", "parentId": null }))
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    for bad in ["", "a/b", "a\\b", "tab\there"] {
        let (s, _) = up
            .post("/api/folders", json!({ "name": bad, "parentId": null }))
            .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{bad:?}");
    }
    let (s, _) = up
        .post("/api/folders", json!({ "name": "X", "parentId": "nope" }))
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let (s, v) = up
        .post("/api/folders", json!({ "name": "Sub", "parentId": films }))
        .await;
    assert_eq!(s, StatusCode::CREATED);
    let sub = v["folder"]["id"].as_str().unwrap().to_owned();

    // Cycles.
    for target in [&films, &sub] {
        let (s, v) = up
            .patch(
                &format!("/api/folders/{films}"),
                json!({ "parentId": target }),
            )
            .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
    }

    // Listing with breadcrumbs (root → current).
    let (s, v) = viewer.get(&format!("/api/library?folder={sub}")).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["folder"]["id"], sub.as_str());
    let crumbs: Vec<_> = v["breadcrumbs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(crumbs, ["Films", "Sub"]);
    let (s, v) = viewer.get("/api/library").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["folder"], Value::Null);
    assert_eq!(v["breadcrumbs"], json!([]));
    assert_eq!(v["folders"][0]["name"], "Films");
    let (s, _) = viewer.get("/api/library?folder=nope").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, v) = viewer.get("/api/library/folders").await;
    assert_eq!(v["folders"].as_array().unwrap().len(), 2);

    // Rename: creator and managers yes, others no.
    let (s, _) = viewer
        .patch(&format!("/api/folders/{sub}"), json!({ "name": "Nope" }))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, v) = manager
        .patch(&format!("/api/folders/{sub}"), json!({ "name": "Series" }))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["folder"]["name"], "Series");
    // Move to root and back.
    let (s, v) = up
        .patch(&format!("/api/folders/{sub}"), json!({ "parentId": null }))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["folder"]["parentId"], Value::Null);
    let (s, _) = up
        .patch(&format!("/api/folders/{sub}"), json!({ "name": "FILMS" }))
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _) = up
        .patch(&format!("/api/folders/{sub}"), json!({ "parentId": films }))
        .await;
    assert_eq!(s, StatusCode::OK);

    // The creator cannot delete a folder holding someone else's content.
    let (s, _) = admin
        .post(
            "/api/folders",
            json!({ "name": "Admin's", "parentId": sub }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, v) = up.delete(&format!("/api/folders/{films}")).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    let (s, _) = viewer.delete(&format!("/api/folders/{films}")).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = manager.delete(&format!("/api/folders/{films}")).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, v) = viewer.get("/api/library/folders").await;
    assert_eq!(v["folders"], json!([]));
}

#[tokio::test]
async fn upload_protocol_and_file_permissions() {
    let app = common::spawn_with_env(&[("SAMEFRAME_MAX_UPLOAD_MB", "1")]).await;
    let (_admin, up, viewer, manager) = users(&app).await;

    let (s, _) = viewer
        .post(
            "/api/uploads",
            json!({ "name": "a.mp4", "size": 10, "folderId": null }),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, v) = up
        .post(
            "/api/uploads",
            json!({ "name": "big.mp4", "size": 2 * 1024 * 1024, "folderId": null }),
        )
        .await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE, "{v}");
    assert_eq!(v["error"]["code"], "too_large");
    let (s, _) = up
        .post(
            "/api/uploads",
            json!({ "name": "a.mp4", "size": 0, "folderId": null }),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = up
        .post(
            "/api/uploads",
            json!({ "name": "a.mp4", "size": 5, "folderId": "nope" }),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let data = b"this is certainly not a video file".to_vec();
    let (s, v) = up
        .post(
            "/api/uploads",
            json!({ "name": "notes.mp4", "size": data.len(), "folderId": null }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(v["upload"]["received"], 0);
    assert_eq!(v["upload"]["chunkSize"], 8 * 1024 * 1024);
    let id = v["upload"]["id"].as_str().unwrap().to_owned();

    // Only the creator sees it.
    let (s, _) = viewer.get(&format!("/api/uploads/{id}")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let patch = |offset: usize, body: &[u8]| {
        let body = body.to_vec();
        let id = id.clone();
        let up = &up;
        async move {
            up.raw(
                Method::PATCH,
                &format!("/api/uploads/{id}?offset={offset}"),
                &[("content-type", "application/octet-stream")],
                Some(body),
            )
            .await
        }
    };
    let (s, _, body) = patch(0, &data[..10]).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()["received"],
        10
    );
    // Wrong offset → 409 with the server's offset.
    let (s, h, body) = patch(0, &data[..10]).await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(h["upload-offset"], "10");
    let err: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(err["error"]["message"], "10");
    // Too early to complete.
    let (s, _) = up
        .post(&format!("/api/uploads/{id}/complete"), json!({}))
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    // Past the end → 400, nothing written.
    let (s, _, _) = patch(10, &[0u8; 100]).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (_, v) = up.get(&format!("/api/uploads/{id}")).await;
    assert_eq!(v["upload"]["received"], 10);
    // Resume.
    let (s, _, _) = patch(10, &data[10..]).await;
    assert_eq!(s, StatusCode::OK);

    let (s, v) = up
        .post(&format!("/api/uploads/{id}/complete"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let file = v["file"].clone();
    assert_eq!(file["status"], "processing");
    assert_eq!(file["name"], "notes.mp4");
    assert_eq!(file["source"], "upload");
    assert_eq!(file["owner"]["name"], "uploader");
    let fid = file["id"].as_str().unwrap().to_owned();
    // The upload is gone.
    let (s, _) = up.get(&format!("/api/uploads/{id}")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    if media::ffmpeg_available() {
        let f = wait_processed(&up, &fid).await;
        assert_eq!(f["status"], "failed");
        assert_eq!(f["error"], "This is not a playable audio or video file.");
        let (s, _) = up.get(&format!("/api/files/{fid}/stream")).await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }

    // File rights: owner and managers, not others.
    let (s, _) = viewer
        .patch(&format!("/api/files/{fid}"), json!({ "name": "x.mp4" }))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = viewer.delete(&format!("/api/files/{fid}")).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, v) = up
        .patch(
            &format!("/api/files/{fid}"),
            json!({ "name": "Renamed.mp4" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["file"]["name"], "Renamed.mp4");
    let (s, _) = up
        .patch(&format!("/api/files/{fid}"), json!({ "name": "a/b" }))
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = up
        .patch(&format!("/api/files/{fid}"), json!({ "folderId": "nope" }))
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = manager.delete(&format!("/api/files/{fid}")).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = up.get(&format!("/api/files/{fid}")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Cancelling an upload removes its temp file.
    let (_, v) = up
        .post(
            "/api/uploads",
            json!({ "name": "c.mp4", "size": 5, "folderId": null }),
        )
        .await;
    let cid = v["upload"]["id"].as_str().unwrap().to_owned();
    let tmp = app.data.join("tmp").join(format!("upload-{cid}"));
    assert!(tmp.exists());
    let (s, _) = up.delete(&format!("/api/uploads/{cid}")).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert!(!tmp.exists());
}

#[tokio::test]
async fn concurrent_patches_do_not_corrupt() {
    let app = common::spawn().await;
    let (_admin, up, _, _) = users(&app).await;
    const CHUNK: usize = 512 * 1024;
    let data: Vec<u8> = (0..4 * CHUNK).map(|i| (i % 251) as u8).collect();
    let (_, v) = up
        .post(
            "/api/uploads",
            json!({ "name": "race.bin", "size": data.len(), "folderId": null }),
        )
        .await;
    let id = v["upload"]["id"].as_str().unwrap().to_owned();
    // Two identical chunks at offset 0 race: exactly one wins, the other gets 409.
    let path = format!("/api/uploads/{id}?offset=0");
    let send = || up.raw(Method::PATCH, &path, &[], Some(data[..CHUNK].to_vec()));
    let ((s1, ..), (s2, ..)) = tokio::join!(send(), send());
    let mut statuses = [s1, s2];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::CONFLICT]);
    let (_, v) = up.get(&format!("/api/uploads/{id}")).await;
    assert_eq!(v["upload"]["received"], CHUNK);
    let on_disk = std::fs::read(app.data.join("tmp").join(format!("upload-{id}"))).unwrap();
    assert_eq!(on_disk, data[..CHUNK]);
}

#[tokio::test]
async fn mkv_upload_is_remuxed_streamed_and_playable() {
    if !media_tests_enabled("mkv_upload_is_remuxed_streamed_and_playable") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mkv = std::fs::read(media::mkv(dir.path())).unwrap();
    let app = common::spawn().await;
    let (_admin, up, viewer, _) = users(&app).await;
    let mut events = viewer.events().await;

    let (s, v) = up
        .post("/api/folders", json!({ "name": "Clips", "parentId": null }))
        .await;
    assert_eq!(s, StatusCode::CREATED);
    let folder = v["folder"]["id"].as_str().unwrap().to_owned();
    let (e, v) = events.next(Duration::from_secs(5)).await;
    assert_eq!((e.as_str(), &v), ("folder", &json!({ "parentId": null })));

    let file = upload(&up, "Test Clip.mkv", &mkv, Some(&folder)).await;
    let id = file["id"].as_str().unwrap().to_owned();
    assert_eq!(file["folderId"], folder.as_str());

    // SSE: created (processing), then ready.
    let (_, v) = events
        .until(Duration::from_secs(5), |e, v| {
            e == "file" && v["id"] == id.as_str()
        })
        .await;
    assert_eq!(v["status"], "processing");
    let (_, f) = events
        .until(PROCESS_TIMEOUT, |e, v| {
            e == "file" && v["id"] == id.as_str() && v["status"] != "processing"
        })
        .await;
    assert_eq!(f["status"], "ready", "{f}");
    assert_eq!(f["name"], "Test Clip.mp4");
    assert_eq!(f["container"], "mp4");
    assert_eq!(f["mime"], "video/mp4");
    assert_eq!(f["compat"], "ok");
    assert_eq!(f["kind"], "video");
    assert_eq!(f["videoCodec"], "h264");
    assert_eq!(f["audioCodec"], "aac");
    assert_eq!(
        (f["width"].as_i64(), f["height"].as_i64()),
        (Some(320), Some(240))
    );
    assert!((f["duration"].as_f64().unwrap() - 2.0).abs() < 0.3);
    let thumb = f["thumbnail"].as_str().unwrap().to_owned();
    assert!(thumb.starts_with(&format!("/api/files/{id}/thumb?v=")));

    // Thumbnail.
    let (s, h, body) = viewer.raw(Method::GET, &thumb, &[], None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h["content-type"], "image/webp");
    assert_eq!(&body[8..12], b"WEBP");
    let etag = h["etag"].to_str().unwrap().to_owned();
    let (s, _, _) = viewer
        .raw(Method::GET, &thumb, &[("if-none-match", &etag)], None)
        .await;
    assert_eq!(s, StatusCode::NOT_MODIFIED);

    // Full body: fast-start MP4.
    let stream = format!("/api/files/{id}/stream");
    let (s, h, full) = viewer.raw(Method::GET, &stream, &[], None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h["accept-ranges"], "bytes");
    assert_eq!(h["content-type"], "video/mp4");
    assert_eq!(h["cache-control"], "private, max-age=3600");
    assert_eq!(h["content-length"], full.len().to_string().as_str());
    assert_eq!(f["size"], full.len());
    let atoms = media::top_level_atoms(&full);
    let pos = |a: &str| atoms.iter().position(|x| x == a).unwrap();
    assert!(pos("moov") < pos("mdat"), "{atoms:?}");
    let len = full.len();
    let etag = h["etag"].to_str().unwrap().to_owned();

    // Ranges.
    let range = |r: String| {
        let viewer = &viewer;
        let stream = stream.clone();
        async move {
            viewer
                .raw(Method::GET, &stream, &[("range", &r)], None)
                .await
        }
    };
    let (s, h, body) = range("bytes=0-1".into()).await;
    assert_eq!(s, StatusCode::PARTIAL_CONTENT);
    assert_eq!(h["content-range"], format!("bytes 0-1/{len}").as_str());
    assert_eq!(h["content-length"], "2");
    assert_eq!(body, full[..2]);
    let (s, h, body) = range("bytes=100-199".into()).await;
    assert_eq!(s, StatusCode::PARTIAL_CONTENT);
    assert_eq!(h["content-range"], format!("bytes 100-199/{len}").as_str());
    assert_eq!(body, full[100..200]);
    let (s, h, body) = range("bytes=-50".into()).await;
    assert_eq!(s, StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        h["content-range"],
        format!("bytes {}-{}/{len}", len - 50, len - 1).as_str()
    );
    assert_eq!(body, full[len - 50..]);
    let (s, h, body) = range(format!("bytes={}-", len - 10)).await;
    assert_eq!(s, StatusCode::PARTIAL_CONTENT);
    assert_eq!(h["content-length"], "10");
    assert_eq!(body, full[len - 10..]);
    let (s, h, body) = range(format!("bytes={len}-")).await;
    assert_eq!(s, StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(h["content-range"], format!("bytes */{len}").as_str());
    assert!(body.is_empty());
    // If-Range: a stale validator gets the whole file, the current one the range.
    let (s, _, body) = viewer
        .raw(
            Method::GET,
            &stream,
            &[("range", "bytes=0-1"), ("if-range", "\"stale\"")],
            None,
        )
        .await;
    assert_eq!((s, body.len()), (StatusCode::OK, len));
    let (s, _, _) = viewer
        .raw(
            Method::GET,
            &stream,
            &[("range", "bytes=0-1"), ("if-range", &etag)],
            None,
        )
        .await;
    assert_eq!(s, StatusCode::PARTIAL_CONTENT);
    // HEAD.
    let (s, h, body) = viewer.raw(Method::HEAD, &stream, &[], None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h["content-length"], len.to_string().as_str());
    assert!(body.is_empty());

    // Download.
    let (s, h, body) = viewer
        .raw(Method::GET, &format!("/api/files/{id}/download"), &[], None)
        .await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        h["content-disposition"]
            .to_str()
            .unwrap()
            .starts_with("attachment; filename=\"Test Clip.mp4\"")
    );
    assert_eq!(body.len(), len);

    // Search.
    let (_, v) = viewer.get("/api/library/search?q=clip").await;
    assert_eq!(v["files"][0]["id"], id.as_str());
    let (_, v) = viewer.get("/api/library/search?q=clip&kind=audio").await;
    assert_eq!(v["files"], json!([]));
    let (s, _) = viewer.get("/api/library/search?q=c").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (_, v) = viewer.get(&format!("/api/library?folder={folder}")).await;
    assert_eq!(v["files"][0]["id"], id.as_str());

    // Into a room.
    let room = up.create_room("Movie night").await;
    let (mut ws, _) = viewer.ws(&room).await;
    ws.send(json!({ "t": "queue.add", "fileId": id })).await;
    let pb = ws.recv_t("playback").await;
    let m = &pb["playback"]["media"];
    assert_eq!(m["source"], "file");
    assert_eq!(m["kind"], "video");
    assert_eq!(m["ref"], id.as_str());
    assert_eq!(m["url"], format!("/api/files/{id}/stream").as_str());
    assert_eq!(m["title"], "Test Clip");
    assert_eq!(m["thumbnail"], thumb.as_str());
    assert!(m["duration"].as_f64().unwrap() > 1.5);

    // Deleting removes blob + thumbnail and tells everyone.
    let (s, _) = up.delete(&format!("/api/files/{id}")).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, v) = events
        .until(Duration::from_secs(5), |e, _| e == "file.removed")
        .await;
    assert_eq!(v, json!({ "id": id, "folderId": folder }));
    let media_files = walk(&app.data.join("media")).len() + walk(&app.data.join("thumbs")).len();
    assert_eq!(media_files, 0);
    ws.send(json!({ "t": "queue.add", "fileId": id, "id": 7 }))
        .await;
    let err = ws.recv_t("error").await;
    assert_eq!(err["code"], "not_found");
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(walk(&p));
            } else {
                out.push(p);
            }
        }
    }
    out
}

#[tokio::test]
async fn mp4_gets_faststart_and_audio_is_audio() {
    if !media_tests_enabled("mp4_gets_faststart_and_audio_is_audio") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mp4 = std::fs::read(media::mp4_moov_at_end(dir.path())).unwrap();
    let atoms = media::top_level_atoms(&mp4);
    let pos = |atoms: &[String], a: &str| atoms.iter().position(|x| x == a).unwrap();
    assert!(
        pos(&atoms, "mdat") < pos(&atoms, "moov"),
        "fixture: {atoms:?}"
    );
    let m4a = std::fs::read(media::m4a(dir.path())).unwrap();

    let app = common::spawn().await;
    let (_admin, up, _, _) = users(&app).await;

    let f = upload(&up, "slow-start.mp4", &mp4, None).await;
    let f = wait_processed(&up, f["id"].as_str().unwrap()).await;
    assert_eq!(f["status"], "ready", "{f}");
    assert_eq!(f["name"], "slow-start.mp4");
    let (_, _, body) = up
        .raw(
            Method::GET,
            &format!("/api/files/{}/stream", f["id"].as_str().unwrap()),
            &[],
            None,
        )
        .await;
    let atoms = media::top_level_atoms(&body);
    assert!(pos(&atoms, "moov") < pos(&atoms, "mdat"), "{atoms:?}");

    let a = upload(&up, "tone.m4a", &m4a, None).await;
    assert_eq!(a["kind"], "audio");
    let a = wait_processed(&up, a["id"].as_str().unwrap()).await;
    assert_eq!(a["status"], "ready", "{a}");
    assert_eq!(a["kind"], "audio");
    assert_eq!(a["mime"], "audio/mp4");
    assert_eq!(a["container"], "m4a");
    assert_eq!(a["thumbnail"], Value::Null);
    let (s, _) = up
        .get(&format!("/api/files/{}/thumb", a["id"].as_str().unwrap()))
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Admin stats count the library.
    let admin = app.admin().await;
    let (_, v) = admin.get("/api/admin/stats").await;
    assert_eq!(v["files"], 2);
    assert_eq!(
        v["libraryBytes"].as_i64().unwrap(),
        f["size"].as_i64().unwrap() + a["size"].as_i64().unwrap()
    );
    assert!(v["diskTotalBytes"].as_u64().unwrap() > 0);
    assert!(v["ffmpegVersion"].is_string());
}

/// An HLS playlist whose only segment is `segment`.
fn playlist(segment: &str) -> Vec<u8> {
    format!(
        "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:2\n#EXT-X-MEDIA-SEQUENCE:0\n\
         #EXTINF:2.0,\n{segment}\n#EXT-X-ENDLIST\n"
    )
    .into_bytes()
}

#[tokio::test]
async fn crafted_playlists_reach_neither_network_nor_local_files() {
    if !media_tests_enabled("crafted_playlists_reach_neither_network_nor_local_files") {
        return;
    }
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    // A listener on the server's own network that counts every connection attempt.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = hits.clone();
    let accept = tokio::spawn(async move {
        while let Ok((sock, _)) = listener.accept().await {
            counter.fetch_add(1, Ordering::SeqCst);
            drop(sock);
        }
    });
    // A perfectly playable segment on the server's disk: reading it would make the upload
    // `ready` with someone else's bytes.
    let dir = tempfile::tempdir().unwrap();
    let segment = media::ts(dir.path());

    let app = common::spawn().await;
    let (_admin, up, _, _) = users(&app).await;
    let remote = playlist(&format!("http://127.0.0.1:{port}/x.ts"));
    let local = playlist(segment.to_str().unwrap());
    for (name, body) in [("remote.m3u8", remote), ("local.m3u8", local)] {
        let f = upload(&up, name, &body, None).await;
        let f = wait_processed(&up, f["id"].as_str().unwrap()).await;
        assert_eq!(f["status"], "failed", "{name}: {f}");
        assert_eq!(f["error"], "This is not a playable audio or video file.");
    }
    assert_eq!(
        hits.load(Ordering::SeqCst),
        0,
        "ffmpeg connected to the listener"
    );

    // The demuxer/protocol whitelist on its own, independent of the neutral blob name:
    // even a file ffmpeg would treat as a playlist by its extension is refused.
    let never = tokio_util::sync::CancellationToken::new();
    for (name, body) in [
        (
            "remote.m3u8",
            playlist(&format!("http://127.0.0.1:{port}/x.ts")),
        ),
        ("local.m3u8", playlist(segment.to_str().unwrap())),
    ] {
        let path = dir.path().join(name);
        std::fs::write(&path, body).unwrap();
        let probed = sameframe_server::media::probe::probe("ffprobe", &path, &never).await;
        assert!(probed.is_err(), "{name} was read as media");
    }
    assert_eq!(hits.load(Ordering::SeqCst), 0, "ffprobe connected");
    accept.abort();
    // Failed blobs are removed; nothing was ever stored under the user's extension.
    assert!(walk(&app.data.join("media")).is_empty());
}

#[tokio::test]
async fn convert_transcodes_to_h264() {
    if !media_tests_enabled("convert_transcodes_to_h264") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    // MPEG-4 Part 2 in AVI: not web-safe, not remuxable.
    let src = dir.path().join("old.avi");
    let status = std::process::Command::new("ffmpeg")
        .args(["-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc=duration=1:size=160x120:rate=10")
        .args(["-c:v", "mpeg4"])
        .arg(&src)
        .status()
        .unwrap();
    assert!(status.success());
    let bytes = std::fs::read(&src).unwrap();

    let app = common::spawn().await;
    let (_admin, up, viewer, _) = users(&app).await;
    let f = upload(&up, "old.avi", &bytes, None).await;
    let id = f["id"].as_str().unwrap().to_owned();
    let f = wait_processed(&up, &id).await;
    assert_eq!(
        (f["status"].as_str(), f["compat"].as_str()),
        (Some("ready"), Some("transcode"))
    );
    assert_eq!(f["videoCodec"], "mpeg4");

    let (s, _) = viewer
        .post(&format!("/api/files/{id}/convert"), json!({}))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, v) = up
        .post(&format!("/api/files/{id}/convert"), json!({}))
        .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");
    assert_eq!(v["file"]["status"], "processing");
    let f = wait_processed(&up, &id).await;
    assert_eq!(f["status"], "ready", "{f}");
    assert_eq!(f["compat"], "ok");
    assert_eq!(f["videoCodec"], "h264");
    assert_eq!(f["name"], "old.mp4");
    assert_eq!(f["error"], Value::Null);
    // Exactly one blob remains.
    assert_eq!(walk(&app.data.join("media")).len(), 1);
}

#[tokio::test]
async fn uploads_respect_disk_space_and_per_user_limits() {
    let app = common::spawn_with_env(&[
        ("SAMEFRAME_MIN_FREE_MB", "0"),
        ("SAMEFRAME_MAX_UPLOAD_MB", "1000000000"),
    ])
    .await;
    let (_admin, up, _, _) = users(&app).await;
    let create = |size: u64| {
        let up = &up;
        async move {
            up.post(
                "/api/uploads",
                json!({ "name": "big.mkv", "size": size, "folderId": null }),
            )
            .await
        }
    };

    // Declared-but-unreceived bytes of open uploads are reserved.
    let (free, _) = sameframe_server::util::disk_space(&app.data).unwrap();
    let part = free / 10 * 6;
    let (s, v) = create(part).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let first = v["upload"]["id"].as_str().unwrap().to_owned();
    let (s, v) = create(part).await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE, "{v}");
    assert_eq!(v["error"]["code"], "too_large");
    up.delete(&format!("/api/uploads/{first}")).await;
    let (s, v) = create(part).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    up.delete(&format!(
        "/api/uploads/{}",
        v["upload"]["id"].as_str().unwrap()
    ))
    .await;

    // At most 20 unfinished uploads per user.
    let mut ids = Vec::new();
    for _ in 0..20 {
        let (s, v) = create(10).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        ids.push(v["upload"]["id"].as_str().unwrap().to_owned());
    }
    let (s, v) = create(10).await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS, "{v}");
    assert_eq!(v["error"]["code"], "rate_limited");
    let tmp_files = std::fs::read_dir(app.data.join("tmp")).unwrap().count();
    assert_eq!(tmp_files, 20, "a refused upload leaves no temp file");
    up.delete(&format!("/api/uploads/{}", ids[0])).await;
    assert_eq!(create(10).await.0, StatusCode::CREATED);
}

#[tokio::test]
async fn uploads_stop_at_the_free_space_floor() {
    // A floor no disk can satisfy: nothing new is accepted.
    let app = common::spawn_with_env(&[("SAMEFRAME_MIN_FREE_MB", "1000000000000")]).await;
    let admin = app.admin().await;
    let (up, up_id) = app
        .user(&admin, "uploader", json!({ "canUpload": true }))
        .await;
    let (s, v) = up
        .post(
            "/api/uploads",
            json!({ "name": "a.mp4", "size": 10, "folderId": null }),
        )
        .await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE, "{v}");

    // An upload opened before the disk filled up cannot write any further.
    let db = sameframe_server::db::connect(&app.data.join("sameframe.db"))
        .await
        .unwrap();
    let new = sameframe_server::db::uploads::NewUpload {
        id: "up1",
        user_id: &up_id,
        folder_id: None,
        name: "a.mp4",
        size: 10,
    };
    let ok = sameframe_server::db::uploads::insert(&db, &new, 1, 20, None, 0)
        .await
        .unwrap();
    assert!(ok);
    db.close().await;
    let (s, _, body) = up
        .raw(
            Method::PATCH,
            "/api/uploads/up1?offset=0",
            &[("content-type", "application/octet-stream")],
            Some(vec![0u8; 10]),
        )
        .await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE);
    let err: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        err["error"]["message"],
        "The server is running out of disk space."
    );
    let (_, v) = up.get("/api/uploads/up1").await;
    assert_eq!(v["upload"]["received"], 0);
}
