//! One tokio task per live room. It owns the [`RoomState`], applies messages in order,
//! fans out broadcasts (serialised once, shared by reference count) and hands database
//! writes to a sequential persistence task so the hot path never waits on IO.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axum::extract::ws::Utf8Bytes;
use serde_json::Number;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::protocol::{
    CLOSE_GOING_AWAY, ClientFrame, ErrorCode, KickReason, Media, MediaSource, QueueMode,
    RoomSettingsPatch, ServerMsg, UserRef,
};
use super::registry::{LiveInfo, NowPlaying, Registry};
use super::state::{
    CmdError, ConnId, Effect, JoinOutcome, MediaRequest, PersistOp, RoomInit, RoomState, Target,
    UserBrief,
};
use crate::db;
use crate::media::{library_lookup, resolve};
use crate::util;

/// Capacity of the actor mailbox.
const MAILBOX: usize = 1024;
/// Playback snapshots are written at most this often while the room is active.
const FLUSH_INTERVAL_MS: i64 = 5_000;
/// An empty room's actor unloads after this long.
const IDLE_UNLOAD_MS: i64 = 60_000;

static NEXT_CONN: AtomicU64 = AtomicU64::new(1);

pub fn next_conn_id() -> ConnId {
    NEXT_CONN.fetch_add(1, Ordering::Relaxed)
}

/// Something for a connection's writer task.
#[derive(Debug)]
pub enum Outbound {
    Text(Utf8Bytes),
    Close(u16, &'static str),
}

/// The sending half of a connection: a bounded queue plus a kill switch.
#[derive(Clone)]
pub struct Outbox {
    pub tx: mpsc::Sender<Outbound>,
    pub cancel: CancellationToken,
}

impl Outbox {
    /// Queues a frame. `false` if the queue is full (slow consumer) or closed.
    pub fn push(&self, text: Utf8Bytes) -> bool {
        self.tx.try_send(Outbound::Text(text)).is_ok()
    }

    /// Sends `kicked {reason}` and closes with the matching code.
    pub fn kick(&self, reason: KickReason) {
        let text = encode(&ServerMsg::Kicked { reason });
        let ok = self.tx.try_send(Outbound::Text(text)).is_ok()
            && self
                .tx
                .try_send(Outbound::Close(reason.close_code(), "kicked"))
                .is_ok();
        if !ok {
            self.cancel.cancel();
        }
    }

    pub fn close(&self, code: u16, reason: &'static str) {
        if self.tx.try_send(Outbound::Close(code, reason)).is_err() {
            self.cancel.cancel();
        }
    }
}

/// Serialises a server message once; the result is cheap to clone.
pub fn encode(msg: &ServerMsg) -> Utf8Bytes {
    Utf8Bytes::from(serde_json::to_string(msg).expect("server messages serialize"))
}

/// Which of a user's sessions to end.
#[derive(Debug, Clone, Copy)]
pub enum SessionFilter {
    All,
    Except([u8; 32]),
    Only([u8; 32]),
}

impl SessionFilter {
    fn matches(&self, session: &[u8; 32]) -> bool {
        match self {
            SessionFilter::All => true,
            SessionFilter::Except(s) => s != session,
            SessionFilter::Only(s) => s == session,
        }
    }
}

pub enum ActorMsg {
    /// A new connection. `reply` is `true` when accepted, `false` when refused (the
    /// `kicked` message has been queued). A dropped reply means the actor is unloading:
    /// look the room up again.
    Join {
        conn: ConnId,
        user: UserBrief,
        session: [u8; 32],
        out: Outbox,
        reply: oneshot::Sender<bool>,
    },
    Leave {
        conn: ConnId,
    },
    Command {
        conn: ConnId,
        frame: ClientFrame,
    },
    Resolved {
        conn: ConnId,
        id: Option<Number>,
        mode: QueueMode,
        result: Result<Media, CmdError>,
    },
    RoomUpdated {
        name: Option<String>,
        settings: Option<RoomSettingsPatch>,
    },
    UserUpdated(UserBrief),
    EndSessions {
        user_id: String,
        filter: SessionFilter,
        reason: KickReason,
    },
    Delete,
    Shutdown,
}

struct ConnEntry {
    user_id: String,
    session: [u8; 32],
    out: Outbox,
}

enum PersistJob {
    Op(PersistOp),
    Playback(String, i64),
}

struct Actor {
    state: RoomState,
    registry: Registry,
    generation: u64,
    live: Arc<LiveInfo>,
    me: mpsc::WeakSender<ActorMsg>,
    conns: HashMap<ConnId, ConnEntry>,
    persist: mpsc::UnboundedSender<PersistJob>,
    /// `seq` of the last playback seen, to detect changes.
    seen_seq: u64,
    playback_dirty: bool,
    last_flush: i64,
    empty_since: Option<i64>,
    deleted: bool,
}

/// Spawns the actor (and its persistence task) and returns its mailbox.
pub fn spawn(
    registry: Registry,
    init: RoomInit,
    live: Arc<LiveInfo>,
    generation: u64,
) -> mpsc::Sender<ActorMsg> {
    let (tx, rx) = mpsc::channel(MAILBOX);
    let (ptx, prx) = mpsc::unbounded_channel();
    let room_id = init.id.clone();
    let state = RoomState::new(init);
    let now = util::now_ms();
    let actor = Actor {
        seen_seq: state.playback().seq,
        state,
        registry: registry.clone(),
        generation,
        live,
        me: tx.downgrade(),
        conns: HashMap::new(),
        persist: ptx,
        playback_dirty: false,
        last_flush: now,
        empty_since: Some(now),
        deleted: false,
    };
    actor.publish_live();
    registry
        .tasks()
        .spawn(persist_loop(registry.db().clone(), room_id, prx));
    registry.tasks().spawn(actor.run(rx));
    tx
}

impl Actor {
    async fn run(mut self, mut rx: mpsc::Receiver<ActorMsg>) {
        tracing::debug!(room = %self.state.id(), "room loaded");
        loop {
            let now = util::now_ms();
            let wake = self.next_wake();
            let sleep = async {
                match wake {
                    Some(t) => {
                        let ms = (t - now).max(0) as u64;
                        tokio::time::sleep_until(Instant::now() + Duration::from_millis(ms)).await
                    }
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                msg = rx.recv() => match msg {
                    Some(m) => {
                        if !self.handle(m) {
                            break;
                        }
                    }
                    None => break,
                },
                () = sleep => {
                    if !self.on_timer() {
                        // Idle: unregister first so new joins spawn a fresh actor, then
                        // refuse anything already queued (joins retry the lookup).
                        self.registry.remove(self.state.id(), self.generation);
                        rx.close();
                        while rx.recv().await.is_some() {}
                        break;
                    }
                }
            }
        }
        if !self.deleted {
            self.flush_playback(util::now_ms(), true);
        }
        tracing::debug!(room = %self.state.id(), "room unloaded");
    }

    fn next_wake(&self) -> Option<i64> {
        let mut wake = self.state.next_deadline();
        let mut consider = |t: i64| wake = Some(wake.map_or(t, |w| w.min(t)));
        if self.playback_dirty {
            consider(self.last_flush + FLUSH_INTERVAL_MS);
        }
        if let Some(since) = self.empty_since {
            consider(since + IDLE_UNLOAD_MS);
        }
        wake
    }

    /// Timer work. Returns `false` when the actor should unload.
    fn on_timer(&mut self) -> bool {
        let now = util::now_ms();
        let fx = self.state.tick(now);
        self.apply(now, fx);
        if self.playback_dirty && now - self.last_flush >= FLUSH_INTERVAL_MS {
            self.flush_playback(now, false);
        }
        self.empty_since
            .is_none_or(|since| now - since < IDLE_UNLOAD_MS)
    }

    /// Handles one message. Returns `false` when the actor must stop.
    fn handle(&mut self, msg: ActorMsg) -> bool {
        let now = util::now_ms();
        match msg {
            ActorMsg::Join {
                conn,
                user,
                session,
                out,
                reply,
            } => {
                let user_id = user.id.clone();
                self.conns.insert(
                    conn,
                    ConnEntry {
                        user_id,
                        session,
                        out,
                    },
                );
                match self.state.join(now, conn, user) {
                    JoinOutcome::Accepted(fx) => {
                        self.empty_since = None;
                        self.apply(now, fx);
                        let _ = reply.send(true);
                    }
                    JoinOutcome::Refused(fx) => {
                        self.apply(now, fx);
                        self.conns.remove(&conn);
                        let _ = reply.send(false);
                    }
                }
            }
            ActorMsg::Leave { conn } => {
                self.conns.remove(&conn);
                let fx = self.state.leave(now, conn);
                self.apply(now, fx);
            }
            ActorMsg::Command { conn, frame } => {
                let fx = self.state.command(now, conn, frame.id, frame.cmd);
                self.apply(now, fx);
            }
            ActorMsg::Resolved {
                conn,
                id,
                mode,
                result,
            } => {
                let fx = self.state.queue_resolved(now, conn, id, mode, result);
                self.apply(now, fx);
            }
            ActorMsg::RoomUpdated { name, settings } => {
                let fx = self.state.external_update(name, settings);
                self.apply(now, fx);
            }
            ActorMsg::UserUpdated(user) => {
                let fx = self.state.user_updated(user);
                self.apply(now, fx);
            }
            ActorMsg::EndSessions {
                user_id,
                filter,
                reason,
            } => {
                let ended: Vec<ConnId> = self
                    .conns
                    .iter()
                    .filter(|(_, e)| e.user_id == user_id && filter.matches(&e.session))
                    .map(|(c, _)| *c)
                    .collect();
                if !ended.is_empty() {
                    for c in &ended {
                        if let Some(e) = self.conns.remove(c) {
                            e.out.kick(reason);
                        }
                    }
                    let fx = self.state.disconnect(now, &ended);
                    self.apply(now, fx);
                }
            }
            ActorMsg::Delete => {
                self.deleted = true;
                for (_, e) in self.conns.drain() {
                    e.out.kick(KickReason::RoomDeleted);
                }
                return false;
            }
            ActorMsg::Shutdown => {
                for (_, e) in self.conns.drain() {
                    e.out.close(CLOSE_GOING_AWAY, "server shutting down");
                }
                return false;
            }
        }
        true
    }

    /// Carries out effects; connections that cannot keep up are dropped (they reconnect
    /// and get a fresh `hello`), which may produce further effects.
    fn apply(&mut self, now: i64, fx: Vec<Effect>) {
        let mut pending = fx;
        while !pending.is_empty() {
            let mut slow: Vec<ConnId> = Vec::new();
            for e in pending.drain(..) {
                self.apply_one(e, &mut slow);
            }
            for c in slow {
                if let Some(e) = self.conns.remove(&c) {
                    tracing::debug!(conn = c, "dropping slow connection");
                    e.out.cancel.cancel();
                    pending.extend(self.state.leave(now, c));
                }
            }
        }
        self.after_change(now);
    }

    fn apply_one(&mut self, e: Effect, slow: &mut Vec<ConnId>) {
        match e {
            Effect::Send(target, msg) => {
                let text = encode(&msg);
                let mut send = |c: &ConnId, entry: &ConnEntry| {
                    if !entry.out.push(text.clone()) && !entry.out.tx.is_closed() {
                        slow.push(*c);
                    }
                };
                match target {
                    Target::All => self.conns.iter().for_each(|(c, e)| send(c, e)),
                    Target::AllExcept(skip) => self
                        .conns
                        .iter()
                        .filter(|(c, _)| **c != skip)
                        .for_each(|(c, e)| send(c, e)),
                    Target::Conns(list) => {
                        for c in &list {
                            if let Some(e) = self.conns.get(c) {
                                send(c, e);
                            }
                        }
                    }
                }
            }
            Effect::Kick { conns, reason } => {
                for c in conns {
                    if let Some(e) = self.conns.remove(&c) {
                        e.out.kick(reason);
                    }
                }
            }
            Effect::Persist(op) => {
                let _ = self.persist.send(PersistJob::Op(op));
            }
            Effect::Resolve {
                conn,
                user,
                id,
                request,
                mode,
            } => self.spawn_resolve(conn, user, id, request, mode),
        }
    }

    /// Resolves `queue.add` media off the actor and feeds the result back.
    fn spawn_resolve(
        &self,
        conn: ConnId,
        user: UserRef,
        id: Option<Number>,
        request: MediaRequest,
        mode: QueueMode,
    ) {
        let me = self.me.clone();
        let db = self.registry.db().clone();
        let http = self.registry.http().clone();
        self.registry.tasks().spawn(async move {
            let result = resolve_media(&db, &http, request, user).await;
            if let Some(tx) = me.upgrade() {
                let _ = tx
                    .send(ActorMsg::Resolved {
                        conn,
                        id,
                        mode,
                        result,
                    })
                    .await;
            }
        });
    }

    /// Bookkeeping after every state change: live info, dirty playback, emptiness.
    fn after_change(&mut self, now: i64) {
        let seq = self.state.playback().seq;
        if seq != self.seen_seq {
            self.seen_seq = seq;
            self.playback_dirty = true;
        }
        if self.state.connection_count() == 0 {
            if self.empty_since.is_none() {
                self.empty_since = Some(now);
                self.flush_playback(now, true);
            }
        } else {
            self.empty_since = None;
        }
        self.publish_live();
    }

    fn publish_live(&self) {
        self.live
            .online
            .store(self.state.online_users(), Ordering::Relaxed);
        let np = self.state.playback().media.as_ref().map(NowPlaying::from);
        let mut slot = self.live.now_playing.lock().expect("live lock");
        if *slot != np {
            *slot = np;
        }
    }

    fn flush_playback(&mut self, now: i64, force: bool) {
        if !self.playback_dirty || self.deleted {
            return;
        }
        if !force && now - self.last_flush < FLUSH_INTERVAL_MS {
            return;
        }
        let snapshot = self.state.resume_snapshot(now);
        let json = serde_json::to_string(&snapshot).expect("playback serializes");
        let _ = self.persist.send(PersistJob::Playback(json, now));
        self.playback_dirty = false;
        self.last_flush = now;
    }
}

/// Turns a `queue.add` request into a queue entry.
async fn resolve_media(
    db: &sqlx::SqlitePool,
    http: &reqwest::Client,
    request: MediaRequest,
    added_by: UserRef,
) -> Result<Media, CmdError> {
    let id = util::new_id();
    let added_at = util::now_ms();
    match request {
        MediaRequest::Url(url) => {
            let c = resolve::resolve(http, &url)
                .await
                .map_err(|e| CmdError::new(ErrorCode::BadRequest, e.0))?;
            let m = c.media;
            Ok(Media {
                id,
                source: m.source,
                kind: m.kind,
                url: m.url,
                ref_: m.ref_,
                title: m.title,
                thumbnail: m.thumbnail,
                duration: m.duration,
                added_by,
                added_at,
            })
        }
        MediaRequest::File(file_id) => {
            let file = library_lookup::ready_file(db, &file_id)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, "library lookup failed");
                    CmdError::new(ErrorCode::BadRequest, "Could not look up that file.")
                })?
                .ok_or_else(|| {
                    CmdError::new(ErrorCode::NotFound, "That file is not available to play.")
                })?;
            Ok(Media {
                id,
                source: MediaSource::File,
                kind: file.kind,
                url: format!("/api/files/{}/stream", file.id),
                ref_: Some(file.id),
                title: file.title,
                thumbnail: file.thumbnail,
                duration: file.duration,
                added_by,
                added_at,
            })
        }
    }
}

/// Applies database writes for one room, strictly in order.
async fn persist_loop(
    db: sqlx::SqlitePool,
    room_id: String,
    mut rx: mpsc::UnboundedReceiver<PersistJob>,
) {
    while let Some(job) = rx.recv().await {
        let res = match &job {
            PersistJob::Playback(json, now) => {
                db::rooms::save_playback(&db, &room_id, json, *now).await
            }
            PersistJob::Op(PersistOp::Queue(items)) => {
                db::rooms::save_queue(&db, &room_id, items).await
            }
            PersistJob::Op(PersistOp::Room {
                name,
                owner_id,
                settings,
            }) => db::rooms::update(&db, &room_id, name, owner_id, settings).await,
            PersistJob::Op(PersistOp::Member {
                user_id,
                role,
                overrides,
                banned,
            }) => {
                db::rooms::upsert_member(
                    &db,
                    &room_id,
                    user_id,
                    *role,
                    overrides,
                    *banned,
                    util::now_ms(),
                )
                .await
            }
        };
        if let Err(e) = res {
            // Expected when the room or user was deleted concurrently.
            tracing::debug!(room = %room_id, error = %e, "room write skipped");
        }
    }
}
