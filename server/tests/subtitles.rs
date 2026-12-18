//! Subtitle tracks: uploads, decoding, conversion, rights, limits, embedded extraction and
//! room updates (PROTOCOL §2.6 "Subtitles"). Needs ffmpeg; skipped without it.

mod common;

use std::time::Duration;

use common::media::{self, media_tests_enabled};
use common::{Client, TestApp};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

const PROCESS_TIMEOUT: Duration = Duration::from_secs(60);

const SRT: &str = "1\r\n00:00:01,000 --> 00:00:02,500\r\n<b>Hello</b> there\r\n\r\n\
    2\r\n00:00:03,000 --> 00:00:04,000\r\nSecond line\r\n\r\n";
const VTT: &str = "WEBVTT\n\nNOTE hidden\n\n00:01.000 --> 00:02.000 align:start\nFrom VTT\n";
const ASS: &str = "[Script Info]\nScriptType: v4.00+\n\n[V4+ Styles]\n\
    Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
    Style: Default,Arial,20,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,1,0,2,10,10,10,1\n\n\
    [Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n\
    Dialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,{\\i1}From ASS{\\i0}\n";

/// A Persian sentence; Windows-1256 spells the yeh as U+064A.
const PERSIAN: &str = "سلام دنیا! این یک زیرنویس فارسی است که برای آزمایش تشخیص خودکار \
    رمزگذاری نوشته شده. گربه‌ها و پرنده‌ها در باغ بازی می‌کنند و ژاله چای می‌نوشد.";

/// Uploads `bytes` as a library file; returns it once processed.
async fn upload_media(c: &Client, name: &str, bytes: &[u8]) -> Value {
    let (s, v) = c
        .post(
            "/api/uploads",
            json!({ "name": name, "size": bytes.len(), "folderId": null }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let id = v["upload"]["id"].as_str().unwrap().to_owned();
    let (s, _, body) = c
        .raw(
            Method::PATCH,
            &format!("/api/uploads/{id}?offset=0"),
            &[("content-type", "application/octet-stream")],
            Some(bytes.to_vec()),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let (s, v) = c
        .post(&format!("/api/uploads/{id}/complete"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let id = v["file"]["id"].as_str().unwrap().to_owned();
    let f = common::wait_json(c, &format!("/api/files/{id}"), PROCESS_TIMEOUT, |v| {
        v["file"]["status"] != "processing"
    })
    .await["file"]
        .clone();
    assert_eq!(f["status"], "ready", "{f}");
    f
}

/// `POST /files/:id/subtitles?<query>` with a raw body.
async fn add(c: &Client, file: &str, query: &str, body: &[u8]) -> (StatusCode, Value) {
    let (s, _, bytes) = c
        .raw(
            Method::POST,
            &format!("/api/files/{file}/subtitles?{query}"),
            &[("content-type", "application/octet-stream")],
            Some(body.to_vec()),
        )
        .await;
    let v = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (s, v)
}

async fn add_ok(c: &Client, file: &str, query: &str, body: &[u8]) -> Value {
    let (s, v) = add(c, file, query, body).await;
    assert_eq!(s, StatusCode::CREATED, "{query}: {v}");
    v
}

/// `GET` of a track's URL: `(status, headers, text)`.
async fn fetch(c: &Client, url: &str) -> (StatusCode, reqwest::header::HeaderMap, String) {
    let (s, h, b) = c.raw(Method::GET, url, &[], None).await;
    (s, h, String::from_utf8(b).unwrap())
}

struct Setup {
    app: TestApp,
    admin: Client,
    owner: Client,
    viewer: Client,
    manager: Client,
    _fixtures: tempfile::TempDir,
    mp4: Vec<u8>,
}

async fn setup() -> Setup {
    let fixtures = tempfile::tempdir().unwrap();
    let mp4 = std::fs::read(media::mp4_moov_at_end(fixtures.path())).unwrap();
    let app = common::spawn().await;
    let admin = app.admin().await;
    let (owner, _) = app
        .user(&admin, "owner", json!({ "canUpload": true }))
        .await;
    let (viewer, _) = app.user(&admin, "viewer", json!({})).await;
    let (manager, _) = app
        .user(&admin, "manager", json!({ "canManageLibrary": true }))
        .await;
    Setup {
        app,
        admin,
        owner,
        viewer,
        manager,
        _fixtures: fixtures,
        mp4,
    }
}

/// Every regular file under `dir` whose name ends with `suffix`.
fn files_ending(dir: &std::path::Path, suffix: &str) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(files_ending(&p, suffix));
        } else if p.to_string_lossy().ends_with(suffix) {
            out.push(p);
        }
    }
    out
}

#[tokio::test]
async fn upload_list_serve_and_edit() {
    if !media_tests_enabled("upload_list_serve_and_edit") {
        return;
    }
    let Setup {
        app,
        owner,
        viewer,
        mp4,
        ..
    } = setup().await;
    let f = upload_media(&owner, "Film.mp4", &mp4).await;
    let id = f["id"].as_str().unwrap();
    assert_eq!(f["subtitles"], json!([]));

    // SubRip, language and label from the file name.
    let v = add_ok(&owner, id, "filename=Film.en-US.forced.srt", SRT.as_bytes()).await;
    assert_eq!(v["detectedEncoding"], "UTF-8");
    assert_eq!(v["preview"], json!(["Hello there", "Second line"]));
    let en = v["subtitle"].clone();
    assert_eq!(en["language"], "en-US");
    assert_eq!(en["label"], "English");
    assert_eq!(en["origin"], "upload");
    assert_eq!(en["fileId"], id);
    let url = en["url"].as_str().unwrap().to_owned();
    assert!(url.starts_with(&format!(
        "/api/subtitles/{}.vtt?v=",
        en["id"].as_str().unwrap()
    )));

    // WebVTT, with an explicit label and language.
    let v = add_ok(
        &owner,
        id,
        "filename=notes.vtt&label=My%20notes&language=DE-ch",
        VTT.as_bytes(),
    )
    .await;
    assert_eq!(v["subtitle"]["language"], "de-CH");
    assert_eq!(v["subtitle"]["label"], "My notes");
    assert_eq!(v["preview"], json!(["From VTT"]));
    // ASS: styling dropped, text kept; no language → label from the file name.
    let v = add_ok(&owner, id, "filename=Styled.ass", ASS.as_bytes()).await;
    assert_eq!(v["subtitle"]["language"], Value::Null);
    assert_eq!(v["subtitle"]["label"], "Styled");
    assert_eq!(v["preview"], json!(["From ASS"]));
    let ass_url = v["subtitle"]["url"].as_str().unwrap().to_owned();

    // Listed in order (language, unknown last) everywhere a LibraryFile appears.
    let (s, v) = viewer.get(&format!("/api/files/{id}/subtitles")).await;
    assert_eq!(s, StatusCode::OK);
    let langs: Vec<Value> = v["subtitles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["language"].clone())
        .collect();
    assert_eq!(langs, [json!("de-CH"), json!("en-US"), Value::Null]);
    let file = viewer.get(&format!("/api/files/{id}")).await.1["file"].clone();
    assert_eq!(file["subtitles"], v["subtitles"]);
    let listing = viewer.get("/api/library").await.1;
    assert_eq!(listing["files"][0]["subtitles"], v["subtitles"]);
    let found = viewer.get("/api/library/search?q=Film").await.1;
    assert_eq!(found["files"][0]["subtitles"], v["subtitles"]);

    // Served as sanitised UTF-8 WebVTT to any signed-in user, never anonymously.
    let (s, h, body) = fetch(&viewer, &url).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h["content-type"], "text/vtt; charset=utf-8");
    assert_eq!(h["x-content-type-options"], "nosniff");
    assert!(h["cache-control"].to_str().unwrap().contains("immutable"));
    assert_eq!(
        body,
        "WEBVTT\n\n00:00:01.000 --> 00:00:02.500\n<b>Hello</b> there\n\n\
         00:00:03.000 --> 00:00:04.000\nSecond line\n"
    );
    let etag = h["etag"].to_str().unwrap().to_owned();
    assert_eq!(etag, format!("\"{}\"", url.rsplit("v=").next().unwrap()));
    let (s, _, _) = viewer
        .raw(Method::GET, &url, &[("if-none-match", &etag)], None)
        .await;
    assert_eq!(s, StatusCode::NOT_MODIFIED);
    let (s, h, _) = fetch(&viewer, url.split('?').next().unwrap()).await;
    assert_eq!(s, StatusCode::OK);
    assert!(h["cache-control"].to_str().unwrap().contains("no-cache"));
    let (_, _, ass_body) = fetch(&viewer, &ass_url).await;
    assert!(
        ass_body.contains("From ASS") && !ass_body.contains("Arial"),
        "{ass_body}"
    );
    assert_eq!(
        app.client().raw(Method::GET, &url, &[], None).await.0,
        StatusCode::UNAUTHORIZED
    );
    let (s, _, _) = fetch(&viewer, "/api/subtitles/nope.vtt").await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // PATCH: label/language validated; language may be cleared.
    let path = format!("/api/subtitles/{}", en["id"].as_str().unwrap());
    let (s, v) = owner
        .patch(
            &path,
            json!({ "label": "  English (forced) ", "language": "en" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["subtitle"]["label"], "English (forced)");
    assert_eq!(v["subtitle"]["language"], "en");
    let (_, v) = owner.patch(&path, json!({ "language": null })).await;
    assert_eq!(v["subtitle"]["language"], Value::Null);
    assert_eq!(v["subtitle"]["label"], "English (forced)");
    for bad in [
        json!({ "label": "" }),
        json!({ "label": "x".repeat(81) }),
        json!({ "label": "a\u{1}b" }),
        json!({ "language": "english language" }),
        json!({ "language": "e" }),
        json!({ "language": format!("en-{}", "x".repeat(40)) }),
    ] {
        let (s, _) = owner.patch(&path, bad.clone()).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{bad}");
    }

    // DELETE removes the row and its blobs.
    let before = files_ending(&app.data.join("media"), ".vtt").len();
    let (s, _) = owner.delete(&path).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(fetch(&viewer, &url).await.0, StatusCode::NOT_FOUND);
    assert_eq!(
        files_ending(&app.data.join("media"), ".vtt").len(),
        before - 1
    );
    let (s, _) = owner.delete(&path).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn persian_windows_1256_and_encoding_override() {
    if !media_tests_enabled("persian_windows_1256_and_encoding_override") {
        return;
    }
    let Setup {
        app: _app,
        owner,
        viewer,
        mp4,
        ..
    } = setup().await;
    let f = upload_media(&owner, "Film.mp4", &mp4).await;
    let id = f["id"].as_str().unwrap();
    let text = PERSIAN.replace('\u{6cc}', "\u{64a}");
    let srt = format!("1\r\n00:00:01,000 --> 00:00:03,000\r\n{text}\r\n\r\n");
    let (cp1256, _, _) = encoding_rs::WINDOWS_1256.encode(&srt);

    let v = add_ok(&owner, id, "filename=Film.fa.srt", &cp1256).await;
    assert_eq!(v["detectedEncoding"], "windows-1256");
    assert_eq!(v["preview"], json!([text]));
    assert_eq!(v["subtitle"]["language"], "fa");
    assert_eq!(v["subtitle"]["label"], "Persian");
    let sub = v["subtitle"]["id"].as_str().unwrap().to_owned();
    let url = v["subtitle"]["url"].as_str().unwrap().to_owned();
    let (_, _, body) = fetch(&viewer, &url).await;
    assert!(body.contains(&text), "{body}");

    // Re-decode with the wrong encoding, then back; the URL version follows the content.
    let path = format!("/api/subtitles/{sub}/encoding");
    let (s, v) = put_encoding(&owner, &path, "windows-1252").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_ne!(v["preview"], json!([text]));
    let wrong_url = v["subtitle"]["url"].as_str().unwrap().to_owned();
    assert_ne!(wrong_url, url);
    let (_, _, body) = fetch(&viewer, &wrong_url).await;
    assert!(!body.contains(&text));
    let (s, v) = put_encoding(&owner, &path, "windows-1256").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["preview"], json!([text]));
    assert_eq!(v["subtitle"]["url"], url);
    let (s, _) = put_encoding(&owner, &path, "klingon").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = put_encoding(&viewer, &path, "utf-8").await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // The override on upload; an unknown label is refused.
    let v = add_ok(&owner, id, "filename=x.srt&encoding=windows-1252", &cp1256).await;
    assert_eq!(v["detectedEncoding"], "windows-1252");
    let (s, v) = add(&owner, id, "filename=x.srt&encoding=klingon", &cp1256).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");

    // UTF-8 with a BOM and UTF-16LE with a BOM.
    let mut bom = b"\xEF\xBB\xBF".to_vec();
    bom.extend_from_slice(srt.as_bytes());
    let v = add_ok(&owner, id, "filename=bom.srt", &bom).await;
    assert_eq!(v["detectedEncoding"], "UTF-8");
    assert_eq!(v["preview"], json!([text]));
    let mut le = vec![0xFF, 0xFE];
    le.extend(srt.encode_utf16().flat_map(u16::to_le_bytes));
    let v = add_ok(&owner, id, "filename=le.srt", &le).await;
    assert_eq!(v["detectedEncoding"], "UTF-16LE");
    assert_eq!(v["preview"], json!([text]));
}

#[tokio::test]
async fn short_legacy_files_are_detected() {
    if !media_tests_enabled("short_legacy_files_are_detected") {
        return;
    }
    let Setup {
        app: _app,
        owner,
        viewer,
        mp4,
        ..
    } = setup().await;
    let f = upload_media(&owner, "Film.mp4", &mp4).await;
    let id = f["id"].as_str().unwrap();
    let srt = |cues: &[&str]| -> String {
        cues.iter()
            .enumerate()
            .map(|(i, t)| {
                format!(
                    "{}\r\n00:00:0{i},000 --> 00:00:0{i},900\r\n{t}\r\n\r\n",
                    i + 1
                )
            })
            .collect()
    };
    // Two short Persian cues: chardetng alone reads them as ISO-8859-6.
    let fa = ["خانه در", "دوست زيرنويس!"];
    let ru = ["Привет, как дела?", "Пойдём домой."];
    let fr = ["Ça va très bien, merci.", "Où est la gare ? Déjà là."];
    let cases: [(&str, &[&str], &'static encoding_rs::Encoding, &str); 4] = [
        (
            "Film.fa.srt",
            &fa,
            encoding_rs::WINDOWS_1256,
            "windows-1256",
        ),
        ("subs.srt", &fa, encoding_rs::WINDOWS_1256, "windows-1256"),
        (
            "Film.ru.srt",
            &ru,
            encoding_rs::WINDOWS_1251,
            "windows-1251",
        ),
        ("film.srt", &fr, encoding_rs::WINDOWS_1252, "windows-1252"),
    ];
    for (name, cues, enc, label) in cases {
        let text = srt(cues);
        let (bytes, _, unmappable) = enc.encode(&text);
        assert!(!unmappable);
        let v = add_ok(&owner, id, &format!("filename={name}"), &bytes).await;
        assert_eq!(v["detectedEncoding"], label, "{name}: {v}");
        assert_eq!(v["preview"], json!(cues), "{name}");
        let url = v["subtitle"]["url"].as_str().unwrap();
        let (s, _, body) = fetch(&viewer, url).await;
        assert_eq!(s, StatusCode::OK);
        for cue in cues {
            assert!(body.contains(cue), "{name}: {body}");
        }
    }
}

/// `PUT /subtitles/:id/encoding`.
async fn put_encoding(c: &Client, path: &str, encoding: &str) -> (StatusCode, Value) {
    let (s, v, _) = c
        .send(Method::PUT, path, Some(json!({ "encoding": encoding })))
        .await;
    (s, v)
}

#[tokio::test]
async fn rights_limits_and_hostile_input() {
    if !media_tests_enabled("rights_limits_and_hostile_input") {
        return;
    }
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let Setup {
        app,
        admin,
        owner,
        viewer,
        manager,
        mp4,
        ..
    } = setup().await;
    let f = upload_media(&owner, "Film.mp4", &mp4).await;
    let id = f["id"].as_str().unwrap();

    // Rights: a plain user may read but not write; canManageLibrary and admins may.
    let (s, _) = add(&viewer, id, "filename=a.srt", SRT.as_bytes()).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let v = add_ok(&manager, id, "filename=a.srt", SRT.as_bytes()).await;
    let path = format!("/api/subtitles/{}", v["subtitle"]["id"].as_str().unwrap());
    assert_eq!(
        viewer.patch(&path, json!({ "label": "x" })).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(viewer.delete(&path).await.0, StatusCode::FORBIDDEN);
    assert_eq!(
        viewer.get(&format!("/api/files/{id}/subtitles")).await.0,
        StatusCode::OK
    );
    assert_eq!(
        admin.patch(&path, json!({ "label": "x" })).await.0,
        StatusCode::OK
    );
    assert_eq!(manager.delete(&path).await.0, StatusCode::NO_CONTENT);
    let (s, _) = add(&owner, "nope", "filename=a.srt", SRT.as_bytes()).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Format, size and content checks.
    let (s, _) = add(&owner, id, "filename=a.sub", SRT.as_bytes()).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = add(&owner, id, "filename=a.m3u8", SRT.as_bytes()).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = add(&owner, id, "label=x", SRT.as_bytes()).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = add(
        &owner,
        id,
        "filename=a.srt&language=not%20a%20tag",
        SRT.as_bytes(),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let big = vec![b'a'; 5 * 1024 * 1024 + 1];
    let (s, _) = add(&owner, id, "filename=big.srt", &big).await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE);
    let (s, v) = add(&owner, id, "filename=junk.srt", b"\x00\x01garbage\xff\xfe").await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    let (s, _) = add(&owner, id, "filename=empty.vtt", b"").await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // Hostile text: a "subtitle" that is an HLS playlist pointing at the network and at a
    // local file. It is read as SubRip text only: nothing is fetched, nothing is opened.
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
    let secret = app.data.join("sameframe.db");
    let hls = format!(
        "#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXTINF:2.0,\nhttp://127.0.0.1:{port}/x.ts\n\
         #EXTINF:2.0,\nfile:{}\n#EXT-X-ENDLIST\n",
        secret.display()
    );
    for name in ["evil.srt", "evil.vtt", "evil.ass"] {
        let (s, v) = add(&owner, id, &format!("filename={name}"), hls.as_bytes()).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{name}: {v}");
    }
    // A real cue whose text names URLs stays plain text.
    let srt =
        format!("1\n00:00:01,000 --> 00:00:02,000\nhttp://127.0.0.1:{port}/a file:/etc/passwd\n");
    let v = add_ok(&owner, id, "filename=urls.srt", srt.as_bytes()).await;
    assert_eq!(
        v["preview"],
        json!([format!("http://127.0.0.1:{port}/a file:/etc/passwd")])
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        hits.load(Ordering::SeqCst),
        0,
        "ffmpeg connected to the listener"
    );
    accept.abort();

    // 32 tracks per file: the 33rd is refused.
    let count = owner.get(&format!("/api/files/{id}/subtitles")).await.1["subtitles"]
        .as_array()
        .unwrap()
        .len();
    for n in count..32 {
        add_ok(&owner, id, &format!("filename=t{n}.srt"), SRT.as_bytes()).await;
    }
    let (s, v) = add(&owner, id, "filename=t33.srt", SRT.as_bytes()).await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    assert_eq!(
        owner.get(&format!("/api/files/{id}/subtitles")).await.1["subtitles"]
            .as_array()
            .unwrap()
            .len(),
        32
    );

    // Deleting the file deletes its tracks: rows and blobs.
    let track = owner.get(&format!("/api/files/{id}/subtitles")).await.1["subtitles"][0]["url"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(!files_ending(&app.data.join("media"), ".vtt").is_empty());
    assert_eq!(
        owner.delete(&format!("/api/files/{id}")).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(fetch(&viewer, &track).await.0, StatusCode::NOT_FOUND);
    assert!(files_ending(&app.data.join("media"), ".vtt").is_empty());
    assert!(files_ending(&app.data.join("media"), ".srt").is_empty());
    assert!(files_ending(&app.data.join("tmp"), ".vtt").is_empty());
}

#[tokio::test]
async fn embedded_tracks_are_extracted_and_survive_convert() {
    if !media_tests_enabled("embedded_tracks_are_extracted_and_survive_convert") {
        return;
    }
    let Setup {
        app, owner, viewer, ..
    } = setup().await;
    let dir = tempfile::tempdir().unwrap();
    let mkv = std::fs::read(media::mkv_with_subtitles(dir.path())).unwrap();
    let f = upload_media(&owner, "Subbed.mkv", &mkv).await;
    let id = f["id"].as_str().unwrap().to_owned();
    // Remuxed to MP4 (audio and video only), the tracks kept apart.
    assert_eq!(f["container"], "mp4");
    let subs = f["subtitles"].as_array().unwrap().clone();
    assert_eq!(subs.len(), 2, "{f}");
    assert_eq!(subs[0]["language"], "en");
    assert_eq!(subs[0]["label"], "English (SDH)");
    assert_eq!(subs[0]["origin"], "embedded");
    assert_eq!(subs[1]["language"], "fa");
    assert_eq!(subs[1]["label"], "Persian");
    let (_, _, en) = fetch(&viewer, subs[0]["url"].as_str().unwrap()).await;
    assert!(
        en.starts_with("WEBVTT\n") && en.contains("Hello <i>world</i>") && en.contains("Bye"),
        "{en}"
    );
    let (_, _, fa) = fetch(&viewer, subs[1]["url"].as_str().unwrap()).await;
    assert!(fa.contains("سلام دنیا"), "{fa}");

    // Embedded tracks have no original to decode again.
    let path = format!(
        "/api/subtitles/{}/encoding",
        subs[0]["id"].as_str().unwrap()
    );
    let (s, _) = put_encoding(&owner, &path, "windows-1256").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // Convert replaces the blob; the tracks stay.
    let (s, v) = owner
        .post(&format!("/api/files/{id}/convert"), json!({}))
        .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");
    let f = common::wait_json(&owner, &format!("/api/files/{id}"), PROCESS_TIMEOUT, |v| {
        v["file"]["status"] == "ready"
    })
    .await["file"]
        .clone();
    assert_eq!(f["subtitles"].as_array().unwrap().len(), 2, "{f}");
    assert_eq!(f["subtitles"], json!(subs));

    // Deleting the file's folder (recursive) removes the tracks' blobs too.
    let (_, v) = owner
        .post("/api/folders", json!({ "name": "Box", "parentId": null }))
        .await;
    let folder = v["folder"]["id"].as_str().unwrap().to_owned();
    let (s, _) = owner
        .patch(&format!("/api/files/{id}"), json!({ "folderId": folder }))
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(files_ending(&app.data.join("media"), ".vtt").len(), 2);
    assert_eq!(
        owner.delete(&format!("/api/folders/{folder}")).await.0,
        StatusCode::NO_CONTENT
    );
    assert!(files_ending(&app.data.join("media"), ".vtt").is_empty());
    assert_eq!(
        fetch(&viewer, subs[0]["url"].as_str().unwrap()).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn rooms_receive_updated_subtitles() {
    if !media_tests_enabled("rooms_receive_updated_subtitles") {
        return;
    }
    let Setup {
        app: _app,
        owner,
        mp4,
        ..
    } = setup().await;
    let f = upload_media(&owner, "Film.mp4", &mp4).await;
    let id = f["id"].as_str().unwrap().to_owned();
    let room = owner.create_room("Movie night").await;
    let (mut ws, _) = owner.ws(&room).await;
    // The file is current and queued once more.
    ws.send(json!({ "t": "queue.add", "fileId": id })).await;
    let m = ws
        .recv_until(|m| m["t"] == "playback" && m["playback"]["media"]["ref"] == id.as_str())
        .await;
    assert_eq!(m["playback"]["media"]["subtitles"], json!([]));
    ws.send(json!({ "t": "queue.add", "fileId": id, "mode": "last" }))
        .await;
    ws.recv_until(|m| m["t"] == "queue" && m["queue"].as_array().unwrap().len() == 1)
        .await;

    // Adding a track updates the current media and the queued entry.
    let v = add_ok(&owner, &id, "filename=Film.fa.srt", SRT.as_bytes()).await;
    let track = v["subtitle"].clone();
    let m = ws
        .recv_until(|m| m["t"] == "playback" && m["playback"]["media"]["subtitles"] != json!([]))
        .await;
    assert_eq!(m["cause"], "media");
    assert_eq!(m["playback"]["media"]["subtitles"], json!([track]));
    let q = ws.recv_t("queue").await;
    assert_eq!(q["queue"][0]["subtitles"], json!([track]));

    // A fresh connection sees it in `hello`.
    let (_, hello) = owner.ws(&room).await;
    assert_eq!(hello["playback"]["media"]["subtitles"], json!([track]));

    // Removing it does the same.
    let (s, _) = owner
        .delete(&format!("/api/subtitles/{}", track["id"].as_str().unwrap()))
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let m = ws
        .recv_until(|m| m["t"] == "playback" && m["playback"]["media"]["subtitles"] == json!([]))
        .await;
    assert_eq!(m["cause"], "media");
    let q = ws.recv_t("queue").await;
    assert_eq!(q["queue"][0]["subtitles"], json!([]));
}
