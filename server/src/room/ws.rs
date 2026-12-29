//! `GET /api/rooms/{id}/ws`: upgrade checks and the per-connection reader/writer tasks.

use std::time::Duration;

use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::response::Response;
use futures_util::{SinkExt, StreamExt};
use sqlx::SqlitePool;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use super::actor::{ActorMsg, Outbound, Outbox, SessionFilter, encode, next_conn_id};
use super::protocol::{
    CLOSE_GOING_AWAY, CLOSE_POLICY, ClientCmd, ClientFrame, ErrorCode, KickReason, ServerMsg,
};
use super::registry::RoomHandle;
use super::state::{ConnId, UserBrief};
use crate::auth::AuthUser;
use crate::db;
use crate::entitlements::{self, RoomTerms};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::util;

/// Maximum size of an incoming frame/message (SDP blobs ride `rtc.signal`).
pub const MAX_MESSAGE_BYTES: usize = 64 * 1024;
/// Per-connection outbound queue; a connection that falls this far behind is dropped.
const OUTBOX_CAPACITY: usize = 256;
const PING_INTERVAL: Duration = Duration::from_secs(15);
const SILENCE_TIMEOUT: Duration = Duration::from_secs(45);
/// How long the writer may take to flush final frames (e.g. `kicked`) after the reader ends.
const WRITER_GRACE: Duration = Duration::from_secs(2);
const CLOSE_INTERNAL: u16 = 1011;
/// Window of the `rtc.signal` message and byte budgets.
pub const SIGNAL_WINDOW_MS: i64 = 10_000;

/// `rtc.signal` messages one connection may send per [`SIGNAL_WINDOW_MS`]: enough for a
/// full call's worth of offers, answers and ICE candidates at once.
pub fn signal_message_limit(call_max: usize) -> u32 {
    (40 * call_max as u32).max(200)
}

/// `rtc.signal` payload bytes (serialised `data`) one connection may send per
/// [`SIGNAL_WINDOW_MS`].
pub fn signal_byte_limit(call_max: usize) -> u64 {
    (64 * 1024 * call_max as u64).max(512 * 1024)
}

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
    // The live room knows of a ban (or its end) before the database does.
    let banned = state
        .rooms
        .is_banned(&room_id, &auth.user.id)
        .unwrap_or(membership == Some(true));
    if banned {
        return Err(ApiError::forbidden("You are banned from this room."));
    }
    let privileged = room.owner_id == auth.user.id || auth.user.is_admin();
    if room.locked && membership.is_none() && !privileged {
        return Err(ApiError::forbidden("This room is locked."));
    }
    // The owner's plan as of now (PRODUCTION §4.3, §5.2, §5.3): read on every join, never cached
    // for the room's lifetime, never per playback command.
    let terms = entitlements::room_terms(&state, &room).await?;
    if terms.suspended && !auth.user.is_admin() {
        return Err(ApiError::plan_required(
            "This room is paused until its owner renews their plan.",
        ));
    }
    if let Some(capacity) = terms.capacity.filter(|_| !auth.user.is_admin()) {
        admit(&state, &room_id, &auth.user.id, capacity).await?;
    }
    Ok(ws
        .max_message_size(MAX_MESSAGE_BYTES)
        .max_frame_size(MAX_MESSAGE_BYTES)
        .on_upgrade(move |socket| connection(state, room_id, auth, terms, socket)))
}

/// Asks the room actor for a seat; `403 room_full` when there is none.
async fn admit(state: &AppState, room_id: &str, user_id: &str, capacity: i64) -> ApiResult<()> {
    let capacity = usize::try_from(capacity).unwrap_or(0);
    for _ in 0..3 {
        let handle = match state.rooms.get_or_load(room_id).await {
            Ok(Some(h)) => h,
            Ok(None) => return Err(ApiError::not_found("This room does not exist.")),
            Err(e) => {
                tracing::warn!(room = %room_id, error = %e, "cannot load room");
                return Err(ApiError::internal());
            }
        };
        let (reply, answer) = oneshot::channel();
        let msg = ActorMsg::Admit {
            user_id: user_id.to_owned(),
            capacity,
            reply,
        };
        if handle.tx.send(msg).await.is_err() {
            continue;
        }
        match answer.await {
            Ok(true) => return Ok(()),
            Ok(false) => {
                return Err(ApiError::room_full(format!(
                    "This room is full ({capacity} of {capacity})."
                )));
            }
            // The actor was unloading: look it up again.
            Err(_) => continue,
        }
    }
    Err(ApiError::internal())
}

async fn connection(
    state: AppState,
    room_id: String,
    auth: AuthUser,
    terms: RoomTerms,
    socket: WebSocket,
) {
    let conn = next_conn_id();
    let (out_tx, out_rx) = mpsc::channel(OUTBOX_CAPACITY);
    let outbox = Outbox {
        tx: out_tx,
        cancel: CancellationToken::new(),
    };
    let (sink, stream) = socket.split();
    let writer = tokio::spawn(write_loop(sink, out_rx, outbox.cancel.clone()));

    match join(&state, &room_id, conn, &auth, terms.calls, &outbox).await {
        JoinResult::Joined(handle) => {
            // A logout or account change made while this socket was joining was announced
            // before the room knew the socket: check the session once more, off the hot path.
            tokio::spawn(revalidate(
                state.db.clone(),
                handle.clone(),
                auth.user.id.clone(),
                auth.session,
            ));
            read_loop(stream, &handle, conn, &outbox, state.config.call_max).await;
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
    calls: bool,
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
            calls,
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

/// Why a session can no longer hold sockets, if it cannot.
pub async fn ended_reason(
    db: &SqlitePool,
    session: &[u8; 32],
    user_id: &str,
    now: i64,
) -> sqlx::Result<Option<KickReason>> {
    Ok(match db::sessions::lookup(db, session, now).await? {
        Some(s) if !s.user.disabled => None,
        Some(_) => Some(KickReason::AccountDisabled),
        None => Some(match db::users::get(db, user_id).await? {
            Some(u) if !u.disabled => KickReason::SignedOut,
            _ => KickReason::AccountDisabled,
        }),
    })
}

/// Closes this session's sockets in the room if the session ended meanwhile.
async fn revalidate(db: SqlitePool, handle: RoomHandle, user_id: String, session: [u8; 32]) {
    match ended_reason(&db, &session, &user_id, util::now_ms()).await {
        Ok(None) => {}
        Ok(Some(reason)) => {
            let msg = ActorMsg::EndSessions {
                user_id,
                filter: SessionFilter::Only(session),
                reason,
            };
            let _ = handle.tx.send(msg).await;
        }
        Err(e) => tracing::warn!(error = %e, "websocket session re-check failed"),
    }
}

/// Fixed-window counter.
struct Window {
    limit: u64,
    len_ms: i64,
    start: i64,
    count: u64,
}

impl Window {
    fn new(limit: impl Into<u64>, len_ms: i64) -> Self {
        Self {
            limit: limit.into(),
            len_ms,
            start: 0,
            count: 0,
        }
    }

    /// Counts a hit; `false` if over the limit.
    fn hit(&mut self, now: i64) -> bool {
        self.take(now, 1)
    }

    /// Counts `amount` (e.g. bytes); `false` if that goes over the limit. Refused amounts
    /// count too, so a sender over the limit stays cut off until the window ends.
    fn take(&mut self, now: i64, amount: u64) -> bool {
        if now - self.start >= self.len_ms {
            self.start = now;
            self.count = 0;
        }
        self.count = self.count.saturating_add(amount);
        self.count <= self.limit
    }
}

/// Per-connection rate limits (PROTOCOL §3.3, §5.3).
struct Limits {
    overall: Window,
    chat: Window,
    status: Window,
    react: Window,
    /// `rtc.join`, `rtc.leave` and `rtc.state` together: each is fanned out to the room.
    call: Window,
    /// `rtc.signal` only, instead of `overall`: ICE trickle comes in bursts. Messages and
    /// payload bytes, both scaled with the call size.
    signal: Window,
    signal_bytes: Window,
    /// Rate-limit violations; too many and the connection is closed.
    violations: Window,
}

impl Limits {
    fn new(call_max: usize) -> Self {
        Self {
            overall: Window::new(30u32, 1_000),
            chat: Window::new(5u32, 3_000),
            status: Window::new(4u32, 1_000),
            react: Window::new(5u32, 3_000),
            call: Window::new(10u32, 5_000),
            signal: Window::new(signal_message_limit(call_max), SIGNAL_WINDOW_MS),
            signal_bytes: Window::new(signal_byte_limit(call_max), SIGNAL_WINDOW_MS),
            violations: Window::new(50u32, 10_000),
        }
    }
}

async fn read_loop(
    mut stream: futures_util::stream::SplitStream<WebSocket>,
    handle: &RoomHandle,
    conn: ConnId,
    outbox: &Outbox,
    call_max: usize,
) {
    let mut limits = Limits::new(call_max);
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
        let within_limits = match parsed.as_ref().map(|f| &f.cmd) {
            Ok(ClientCmd::RtcSignal { data, .. }) => {
                limits.signal.hit(now) && limits.signal_bytes.take(now, data.len() as u64)
            }
            cmd => {
                limits.overall.hit(now)
                    && match cmd {
                        Ok(ClientCmd::Chat { .. }) => limits.chat.hit(now),
                        Ok(ClientCmd::Status { .. }) => limits.status.hit(now),
                        Ok(ClientCmd::React { .. }) => limits.react.hit(now),
                        Ok(
                            ClientCmd::RtcJoin { .. }
                            | ClientCmd::RtcLeave
                            | ClientCmd::RtcState { .. },
                        ) => limits.call.hit(now),
                        _ => true,
                    }
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::users::{AdminPatch, Caps, NewUser};

    #[tokio::test]
    async fn sessions_ended_during_join_are_detected() {
        let dir = tempfile::tempdir().unwrap();
        let db = db::connect(&dir.path().join("t.db")).await.unwrap();
        let new = NewUser {
            username: "sam",
            display_name: "Sam",
            password_hash: "x",
            role: "user",
            caps: Caps {
                create_rooms: true,
                upload: false,
                download: false,
                manage_library: false,
            },
            avatar_color: "#ffffff",
            email: None,
        };
        db::users::insert(&db, "u1", &new, 1).await.unwrap();
        let (a, b) = ([1u8; 32], [2u8; 32]);
        let now = util::now_ms();
        for s in [&a, &b] {
            db::sessions::insert(&db, s, "u1", 1, now + 60_000, None)
                .await
                .unwrap();
        }
        assert_eq!(ended_reason(&db, &a, "u1", now).await.unwrap(), None);
        // Logged out (that session only).
        db::sessions::delete(&db, &a).await.unwrap();
        assert_eq!(
            ended_reason(&db, &a, "u1", now).await.unwrap(),
            Some(KickReason::SignedOut)
        );
        assert_eq!(ended_reason(&db, &b, "u1", now).await.unwrap(), None);
        // Disabled (even before the sessions are revoked).
        let off = AdminPatch {
            disabled: Some(true),
            ..Default::default()
        };
        db::users::update_admin(&db, "u1", &off).await.unwrap();
        assert_eq!(
            ended_reason(&db, &b, "u1", now).await.unwrap(),
            Some(KickReason::AccountDisabled)
        );
        db::sessions::delete_for_user(&db, "u1", None)
            .await
            .unwrap();
        assert_eq!(
            ended_reason(&db, &b, "u1", now).await.unwrap(),
            Some(KickReason::AccountDisabled)
        );
        // Deleted.
        db::users::delete(&db, "u1").await.unwrap();
        assert_eq!(
            ended_reason(&db, &b, "u1", now).await.unwrap(),
            Some(KickReason::AccountDisabled)
        );
    }
}
