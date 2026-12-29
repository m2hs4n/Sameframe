//! Test harness: an in-process server on an ephemeral port with a temporary data dir.

#![allow(dead_code)]

pub mod media;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use reqwest::header::{COOKIE, ORIGIN, SET_COOKIE};
use reqwest::{Method, StatusCode};
use sameframe_server::config::Config;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::TcpStream;
use tokio::sync::oneshot;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

pub const ADMIN_PASSWORD: &str = "admin-password-1";

pub struct TestApp {
    pub addr: SocketAddr,
    pub base: String,
    /// The data directory (`SAMEFRAME_DATA_DIR`).
    pub data: PathBuf,
    /// The running server's state (e.g. to run housekeeping as if time had passed).
    pub state: sameframe_server::state::AppState,
    _dir: TempDir,
    stop: Option<oneshot::Sender<()>>,
}

impl Drop for TestApp {
    fn drop(&mut self) {
        if let Some(s) = self.stop.take() {
            let _ = s.send(());
        }
    }
}

/// A server in **private** mode: what most tests are about. This build's own default is
/// production mode, so the harness always sets the mode; tests of production mode pass
/// `SAMEFRAME_MODE` themselves.
pub async fn spawn() -> TestApp {
    spawn_full(&[], &[]).await
}

/// Like [`spawn`], with a web build made of `(relative path, contents)` files.
pub async fn spawn_with_web(files: &[(&str, &[u8])]) -> TestApp {
    spawn_full(files, &[]).await
}

/// Like [`spawn`], with extra `SAMEFRAME_*` settings (`SAMEFRAME_MODE` among them).
pub async fn spawn_with_env(env: &[(&str, &str)]) -> TestApp {
    spawn_full(&[], env).await
}

/// Like [`spawn_with_env`], then `tweak` adjusts the parsed config (settings that are not
/// read from the environment, such as the Stripe API base).
pub async fn spawn_with_config(env: &[(&str, &str)], tweak: impl FnOnce(&mut Config)) -> TestApp {
    spawn_inner(&[], env, tweak).await
}

async fn spawn_full(files: &[(&str, &[u8])], env: &[(&str, &str)]) -> TestApp {
    spawn_inner(files, env, |_| {}).await
}

async fn spawn_inner(
    files: &[(&str, &[u8])],
    env: &[(&str, &str)],
    tweak: impl FnOnce(&mut Config),
) -> TestApp {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().to_str().unwrap().to_owned();
    let web = format!("{data}/web");
    for (path, contents) in files {
        let full = std::path::Path::new(&web).join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, contents).unwrap();
    }
    let config = Config::from_lookup(|k| match k {
        "SAMEFRAME_DATA_DIR" => Some(data.clone()),
        "SAMEFRAME_STATIC_DIR" => Some(web.clone()),
        "SAMEFRAME_ADMIN_PASSWORD" => Some(ADMIN_PASSWORD.into()),
        _ => env
            .iter()
            .find(|(name, _)| *name == k)
            .map(|(_, v)| (*v).to_owned())
            .or_else(|| (k == "SAMEFRAME_MODE").then(|| "private".to_owned())),
    })
    .unwrap();
    let mut config = config;
    tweak(&mut config);
    let (router, state) = sameframe_server::build(config).await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (stop, stopped) = oneshot::channel::<()>();
    tokio::spawn(sameframe_server::serve(
        listener,
        router,
        state.clone(),
        async move {
            let _ = stopped.await;
        },
    ));
    TestApp {
        addr,
        base: format!("http://{addr}"),
        data: dir.path().to_owned(),
        state,
        _dir: dir,
        stop: Some(stop),
    }
}

impl TestApp {
    pub fn client(&self) -> Client {
        Client {
            http: reqwest::Client::new(),
            base: self.base.clone(),
            addr: self.addr,
            cookie: None,
        }
    }

    pub async fn admin(&self) -> Client {
        let mut c = self.client();
        c.login("admin", ADMIN_PASSWORD).await;
        c
    }

    /// Creates a user through the admin API and returns a signed-in client for them.
    pub async fn user(&self, admin: &Client, username: &str, extra: Value) -> (Client, String) {
        let mut body = json!({ "username": username, "password": "password-123" });
        body.as_object_mut()
            .unwrap()
            .extend(extra.as_object().cloned().unwrap_or_default());
        let (s, v) = admin.post("/api/admin/users", body).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        let id = v["user"]["id"].as_str().unwrap().to_owned();
        let mut c = self.client();
        c.login(username, "password-123").await;
        (c, id)
    }
}

pub struct Client {
    pub http: reqwest::Client,
    pub base: String,
    pub addr: SocketAddr,
    pub cookie: Option<String>,
}

impl Client {
    /// Sends a request with a same-origin `Origin` header and the session cookie.
    pub async fn send(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value, reqwest::header::HeaderMap) {
        let mut req = self
            .http
            .request(method, format!("{}{path}", self.base))
            .header(ORIGIN, &self.base);
        if let Some(c) = &self.cookie {
            req = req.header(COOKIE, c);
        }
        if let Some(b) = body {
            req = req.json(&b);
        }
        let res = req.send().await.unwrap();
        let status = res.status();
        let headers = res.headers().clone();
        let text = res.text().await.unwrap();
        let v = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap_or(Value::String(text))
        };
        (status, v, headers)
    }

    pub async fn get(&self, path: &str) -> (StatusCode, Value) {
        let (s, v, _) = self.send(Method::GET, path, None).await;
        (s, v)
    }
    pub async fn post(&self, path: &str, body: Value) -> (StatusCode, Value) {
        let (s, v, _) = self.send(Method::POST, path, Some(body)).await;
        (s, v)
    }
    pub async fn patch(&self, path: &str, body: Value) -> (StatusCode, Value) {
        let (s, v, _) = self.send(Method::PATCH, path, Some(body)).await;
        (s, v)
    }
    pub async fn delete(&self, path: &str) -> (StatusCode, Value) {
        let (s, v, _) = self.send(Method::DELETE, path, None).await;
        (s, v)
    }

    /// A request with raw bytes and extra headers; returns the raw response body.
    pub async fn raw(
        &self,
        method: Method,
        path: &str,
        headers: &[(&str, &str)],
        body: Option<Vec<u8>>,
    ) -> (StatusCode, reqwest::header::HeaderMap, Vec<u8>) {
        let mut req = self
            .http
            .request(method, format!("{}{path}", self.base))
            .header(ORIGIN, &self.base);
        if let Some(c) = &self.cookie {
            req = req.header(COOKIE, c);
        }
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        if let Some(b) = body {
            req = req.body(b);
        }
        let res = req.send().await.unwrap();
        let status = res.status();
        let headers = res.headers().clone();
        (status, headers, res.bytes().await.unwrap().to_vec())
    }

    /// Opens `GET /api/events`.
    pub async fn events(&self) -> Sse {
        let res = self
            .http
            .get(format!("{}/api/events", self.base))
            .header(COOKIE, self.cookie.clone().unwrap_or_default())
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(
            res.headers()["content-type"].to_str().unwrap(),
            "text/event-stream"
        );
        Sse {
            res,
            buf: String::new(),
        }
    }

    pub async fn try_login(&mut self, username: &str, password: &str) -> (StatusCode, Value) {
        let (s, v, h) = self
            .send(
                Method::POST,
                "/api/auth/login",
                Some(json!({ "username": username, "password": password })),
            )
            .await;
        if let Some(c) = h.get(SET_COOKIE) {
            let c = c.to_str().unwrap();
            self.cookie = Some(c.split(';').next().unwrap().to_owned());
        }
        (s, v)
    }

    pub async fn login(&mut self, username: &str, password: &str) {
        let (s, v) = self.try_login(username, password).await;
        assert_eq!(s, StatusCode::OK, "login {username}: {v}");
    }

    pub async fn create_room(&self, name: &str) -> String {
        let (s, v) = self.post("/api/rooms", json!({ "name": name })).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        v["room"]["id"].as_str().unwrap().to_owned()
    }

    fn ws_request(&self, room: &str, origin: bool) -> tungstenite::handshake::client::Request {
        let mut req = format!("ws://{}/api/rooms/{room}/ws", self.addr)
            .into_client_request()
            .unwrap();
        if origin {
            req.headers_mut()
                .insert("origin", self.base.parse().unwrap());
        }
        if let Some(c) = &self.cookie {
            req.headers_mut().insert("cookie", c.parse().unwrap());
        }
        req
    }

    /// Connects to a room and returns the socket plus its `hello`.
    pub async fn ws(&self, room: &str) -> (Ws, Value) {
        let (stream, _) = tokio_tungstenite::connect_async(self.ws_request(room, true))
            .await
            .expect("websocket upgrade");
        let mut ws = Ws { stream };
        let hello = ws.recv().await;
        assert_eq!(hello["t"], "hello", "{hello}");
        (ws, hello)
    }

    /// The HTTP status of a refused upgrade.
    pub async fn ws_refused(&self, room: &str, origin: bool) -> u16 {
        match tokio_tungstenite::connect_async(self.ws_request(room, origin)).await {
            Ok(_) => panic!("upgrade unexpectedly succeeded"),
            Err(tungstenite::Error::Http(res)) => res.status().as_u16(),
            Err(e) => panic!("unexpected error: {e}"),
        }
    }
}

pub struct Ws {
    pub stream: WebSocketStream<MaybeTlsStream<TcpStream>>,
}

const RECV_TIMEOUT: Duration = Duration::from_secs(5);

impl Ws {
    pub async fn send(&mut self, v: Value) {
        self.stream
            .send(Message::text(v.to_string()))
            .await
            .unwrap();
    }

    /// Next JSON message (control frames skipped). Panics on close or timeout.
    pub async fn recv(&mut self) -> Value {
        loop {
            let msg = tokio::time::timeout(RECV_TIMEOUT, self.stream.next())
                .await
                .expect("timed out waiting for a message")
                .expect("stream ended")
                .expect("websocket error");
            match msg {
                Message::Text(t) => return serde_json::from_str(t.as_str()).unwrap(),
                Message::Close(f) => panic!("socket closed: {f:?}"),
                _ => continue,
            }
        }
    }

    /// Skips messages until one with `t == kind` arrives.
    pub async fn recv_t(&mut self, kind: &str) -> Value {
        loop {
            let v = self.recv().await;
            if v["t"] == kind {
                return v;
            }
        }
    }

    /// Skips messages until one satisfies `pred`.
    pub async fn recv_until(&mut self, pred: impl Fn(&Value) -> bool) -> Value {
        loop {
            let v = self.recv().await;
            if pred(&v) {
                return v;
            }
        }
    }

    /// Round-trips a command through the room actor (a `queue.remove` of a missing item,
    /// answered with an error echoing `id`). Returns everything received before the answer,
    /// i.e. all broadcasts the actor produced before processing the barrier.
    pub async fn barrier(&mut self, id: u64) -> Vec<Value> {
        self.send(json!({ "t": "queue.remove", "itemId": "__barrier__", "id": id }))
            .await;
        let mut seen = Vec::new();
        loop {
            let v = self.recv().await;
            if v["t"] == "error" && v["re"] == id {
                return seen;
            }
            seen.push(v);
        }
    }

    /// Reads until the server closes; returns the messages seen and the close code.
    pub async fn closed(&mut self) -> (Vec<Value>, Option<u16>) {
        let mut seen = Vec::new();
        loop {
            let next = tokio::time::timeout(RECV_TIMEOUT, self.stream.next())
                .await
                .expect("timed out waiting for close");
            match next {
                None | Some(Err(_)) => return (seen, None),
                Some(Ok(Message::Close(f))) => return (seen, f.map(|f| u16::from(f.code))),
                Some(Ok(Message::Text(t))) => seen.push(serde_json::from_str(t.as_str()).unwrap()),
                Some(Ok(_)) => {}
            }
        }
    }
}

/// A Server-Sent Events reader.
pub struct Sse {
    res: reqwest::Response,
    buf: String,
}

impl Sse {
    /// The next `(event, data)`; comments (keep-alives) are skipped.
    pub async fn next(&mut self, timeout: Duration) -> (String, Value) {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            if let Some(pos) = self.buf.find("\n\n") {
                let block: String = self.buf.drain(..pos + 2).collect();
                let mut event = String::from("message");
                let mut data = String::new();
                for line in block.lines() {
                    if let Some(v) = line.strip_prefix("event:") {
                        event = v.trim().to_owned();
                    } else if let Some(v) = line.strip_prefix("data:") {
                        data.push_str(v.trim_start());
                    }
                }
                if data.is_empty() {
                    continue;
                }
                return (event, serde_json::from_str(&data).unwrap());
            }
            let chunk = tokio::time::timeout_at(deadline, self.res.chunk())
                .await
                .expect("timed out waiting for an SSE event")
                .unwrap()
                .expect("SSE stream ended");
            self.buf.push_str(&String::from_utf8_lossy(&chunk));
        }
    }

    /// Skips events until one satisfies `pred`.
    pub async fn until(
        &mut self,
        timeout: Duration,
        pred: impl Fn(&str, &Value) -> bool,
    ) -> (String, Value) {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            let (e, v) = self.next(left).await;
            if pred(&e, &v) {
                return (e, v);
            }
        }
    }
}

/// Polls `GET path` until `pred` holds on the JSON (or panics after `timeout`).
pub async fn wait_json(
    client: &Client,
    path: &str,
    timeout: Duration,
    pred: impl Fn(&Value) -> bool,
) -> Value {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let (_, v) = client.get(path).await;
        if pred(&v) {
            return v;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "condition not met in time; last: {v}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}
