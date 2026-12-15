//! `GET /api/rooms/{id}/ws`: upgrade checks and the per-connection reader/writer tasks.

use std::time::Duration;

use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::response::Response;
use futures_util::{SinkExt, StreamExt};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use super::actor::{ActorMsg, Outbound, Outbox, encode, next_conn_id};
use super::protocol::{
    CLOSE_GOING_AWAY, CLOSE_POLICY, ClientCmd, ClientFrame, ErrorCode, KickReason, ServerMsg,
};
use super::registry::RoomHandle;
use super::state::{ConnId, UserBrief};
use crate::auth::AuthUser;
use crate::db;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::util;

/// Maximum size of an incoming frame/message.
pub const MAX_MESSAGE_BYTES: usize = 16 * 1024;
/// Per-connection outbound queue; a connection that falls this far behind is dropped.
const OUTBOX_CAPACITY: usize = 256;
const PING_INTERVAL: Duration = Duration::from_secs(15);
const SILENCE_TIMEOUT: Duration = Duration::from_secs(45);
/// How long the writer may take to flush final frames (e.g. `kicked`) after the reader ends.
const WRITER_GRACE: Duration = Duration::from_secs(2);
const CLOSE_INTERNAL: u16 = 1011;

pub async fn upgrade(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    auth: AuthUser,
    ws: WebSocketUpgrade,
) -> ApiResult<Response> {
    let room = db::rooms::get(&state.db, &room_id)
        .await?
        .ok_or_else(|| ApiError::not_found("This room does not exist."))?;
    let membership = db::rooms::membership(&state.db, &room_id, &auth.user.id).await?;
    if membership == Some(true) {
        return Err(ApiError::forbidden("You are banned from this room."));
    }
    let privileged = room.owner_id == auth.user.id || auth.user.is_admin();
    if room.locked && membership.is_none() && !privileged {
        return Err(ApiError::forbidden("This room is locked."));
    }
    Ok(ws
        .max_message_size(MAX_MESSAGE_BYTES)
        .max_frame_size(MAX_MESSAGE_BYTES)
        .on_upgrade(move |socket| connection(state, room_id, auth, socket)))
}

async fn connection(state: AppState, room_id: String, auth: AuthUser, socket: WebSocket) {
    let conn = next_conn_id();
    let (out_tx, out_rx) = mpsc::channel(OUTBOX_CAPACITY);
    let outbox = Outbox {
        tx: out_tx,
        cancel: CancellationToken::new(),
    };
    let (sink, stream) = socket.split();
    let writer = tokio::spawn(write_loop(sink, out_rx, outbox.cancel.clone()));

    match join(&state, &room_id, conn, &auth, &outbox).await {
        JoinResult::Joined(handle) => {
            read_loop(stream, &handle, conn, &outbox).await;
            let _ = handle.tx.send(ActorMsg::Leave { conn }).await;
        }
        JoinResult::Refused => {}
        JoinResult::Gone => outbox.kick(KickReason::RoomDeleted),
        JoinResult::Failed => outbox.close(CLOSE_INTERNAL, "room unavailable"),
    }

    let cancel = outbox.cancel.clone();
    drop(outbox);
    let mut writer = writer;
    if tokio::time::timeout(WRITER_GRACE, &mut writer)
        .await
        .is_err()
    {
        cancel.cancel();
        let _ = writer.await;
    }
}

enum JoinResult {
    Joined(RoomHandle),
    Refused,
    Gone,
    Failed,
}

/// Registers the connection with the room actor, retrying if the actor was unloading.
async fn join(
    state: &AppState,
    room_id: &str,
    conn: ConnId,
    auth: &AuthUser,
    outbox: &Outbox,
) -> JoinResult {
    let user: UserBrief = auth.user.brief();
    for _ in 0..3 {
        let handle = match state.rooms.get_or_load(room_id).await {
            Ok(Some(h)) => h,
            Ok(None) => return JoinResult::Gone,
            Err(e) => {
                tracing::warn!(room = %room_id, error = %e, "cannot load room");
                return JoinResult::Failed;
            }
        };
        let (reply, answer) = oneshot::channel();
        let msg = ActorMsg::Join {
            conn,
            user: user.clone(),
            session: auth.session,
            out: outbox.clone(),
            reply,
        };
        if handle.tx.send(msg).await.is_err() {
            continue;
        }
        match answer.await {
            Ok(true) => return JoinResult::Joined(handle),
            Ok(false) => return JoinResult::Refused,
            Err(_) => continue,
        }
    }
    JoinResult::Failed
}

/// Fixed-window counter.
struct Window {
    limit: u32,
    len_ms: i64,
    start: i64,
    count: u32,
}

impl Window {
    fn new(limit: u32, len_ms: i64) -> Self {
        Self {
            limit,
            len_ms,
            start: 0,
            count: 0,
        }
    }

    /// Counts a hit; `false` if over the limit.
    fn hit(&mut self, now: i64) -> bool {
        if now - self.start >= self.len_ms {
            self.start = now;
            self.count = 0;
        }
        self.count += 1;
        self.count <= self.limit
    }
}

/// Per-connection rate limits (PROTOCOL §3.3).
struct Limits {
    overall: Window,
    chat: Window,
    status: Window,
    /// Rate-limit violations; too many and the connection is closed.
    violations: Window,
}

impl Limits {
    fn new() -> Self {
        Self {
            overall: Window::new(30, 1_000),
            chat: Window::new(5, 3_000),
            status: Window::new(4, 1_000),
            violations: Window::new(50, 10_000),
        }
    }
}

async fn read_loop(
    mut stream: futures_util::stream::SplitStream<WebSocket>,
    handle: &RoomHandle,
    conn: ConnId,
    outbox: &Outbox,
) {
    let mut limits = Limits::new();
    let reply = |msg: ServerMsg| {
        // A full queue here means the actor will drop the connection anyway.
        let _ = outbox.push(encode(&msg));
    };
    let error = |code: ErrorCode, message: &str, re| ServerMsg::Error {
        code,
        message: message.to_owned(),
        re,
    };

    loop {
        let next = tokio::select! {
            () = outbox.cancel.cancelled() => return,
            r = tokio::time::timeout(SILENCE_TIMEOUT, stream.next()) => r,
        };
        let msg = match next {
            Ok(Some(Ok(m))) => m,
            Ok(None) | Ok(Some(Err(_))) => return,
            Err(_) => {
                tracing::debug!(conn, "closing silent connection");
                outbox.close(CLOSE_GOING_AWAY, "timeout");
                return;
            }
        };
        let text = match msg {
            Message::Text(t) => t,
            Message::Binary(_) => {
                outbox.close(CLOSE_POLICY, "binary frames are not supported");
                return;
            }
            Message::Close(_) => return,
            Message::Ping(_) | Message::Pong(_) => continue,
        };

        let now = util::now_ms();
        let parsed = ClientFrame::parse(&text);
        let within_limits = limits.overall.hit(now)
            && match parsed.as_ref().map(|f| &f.cmd) {
                Ok(ClientCmd::Chat { .. }) => limits.chat.hit(now),
                Ok(ClientCmd::Status { .. }) => limits.status.hit(now),
                _ => true,
            };
        if !within_limits {
            if !limits.violations.hit(now) {
                outbox.close(CLOSE_POLICY, "too many messages");
                return;
            }
            let re = match &parsed {
                Ok(f) => f.id.clone(),
                Err(e) => e.id.clone(),
            };
            reply(error(ErrorCode::RateLimited, "Slow down a little.", re));
            continue;
        }
        let frame = match parsed {
            Ok(f) => f,
            Err(e) => {
                reply(error(ErrorCode::BadRequest, &e.message, e.id));
                continue;
            }
        };

        if let ClientCmd::Ping { c } = frame.cmd {
            reply(ServerMsg::Pong {
                c,
                s: util::now_ms(),
            });
            continue;
        }
        if handle
            .tx
            .send(ActorMsg::Command { conn, frame })
            .await
            .is_err()
        {
            outbox.close(CLOSE_GOING_AWAY, "room closed");
            return;
        }
    }
}

async fn write_loop(
    mut sink: futures_util::stream::SplitSink<WebSocket, Message>,
    mut rx: mpsc::Receiver<Outbound>,
    cancel: CancellationToken,
) {
    let mut ping = tokio::time::interval(PING_INTERVAL);
    ping.reset();
    loop {
        tokio::select! {
            () = cancel.cancelled() => break,
            m = rx.recv() => match m {
                Some(Outbound::Text(t)) => {
                    if sink.send(Message::Text(t)).await.is_err() {
                        break;
                    }
                }
                Some(Outbound::Close(code, reason)) => {
                    let frame = CloseFrame { code, reason: reason.into() };
                    let _ = sink.send(Message::Close(Some(frame))).await;
                    break;
                }
                None => break,
            },
            _ = ping.tick() => {
                if sink.send(Message::Ping(Default::default())).await.is_err() {
                    break;
                }
            }
        }
    }
    cancel.cancel();
    let _ = sink.close().await;
}
