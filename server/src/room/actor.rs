//! One tokio task per live room. It owns the [`RoomState`], applies messages in order,
//! fans out broadcasts (serialised once, shared by reference count) and hands database
//! writes to a sequential persistence task so the hot path never waits on IO.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::ws::Utf8Bytes;
use serde_json::Number;
use tokio::sync::{Notify, mpsc, oneshot};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::protocol::{
    CLOSE_GOING_AWAY, ClientFrame, ErrorCode, KickReason, Media, MediaSource, PermOverrides,
    QueueMode, RoomSettings, RoomSettingsPatch, ServerMsg, Subtitle, UserRef,
};
use super::registry::{LiveInfo, NowPlaying, Registry};
use super::state::{
    CmdError, ConnId, Effect, JoinOutcome, MediaRequest, PersistOp, RoomInit, RoomState,
    StoredRole, Target, UserBrief,
};
use crate::db::{self, Scope};
use crate::media::{library_lookup, resolve};
use crate::util;

/// Capacity of the actor mailbox.
const MAILBOX: usize = 1024;
/// Playback snapshots are written at most this often while the room is active.
const FLUSH_INTERVAL_MS: i64 = 5_000;
/// An empty room's actor unloads after this long.
const IDLE_UNLOAD_MS: i64 = 60_000;
/// How long a seat granted to a WebSocket upgrade is held for its `Join` (PRODUCTION §5.2).
const SEAT_HOLD_MS: i64 = 10_000;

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
        /// Calls are available: the owner's plan as of this join (PRODUCTION §5.3).
        calls: bool,
        reply: oneshot::Sender<bool>,
    },
    /// A WebSocket upgrade asks for a seat (PRODUCTION §5.2): `true` when `user_id` is already
    /// here, is the owner, or a seat is free (then it is held for [`SEAT_HOLD_MS`] until the
    /// `Join` arrives). Admins never ask.
    Admit {
        user_id: String,
        capacity: usize,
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
    /// A library file's subtitle tracks changed.
    FileSubtitles {
        file_id: String,
        subtitles: Vec<Subtitle>,
    },
    EndSessions {
        user_id: String,
        filter: SessionFilter,
        reason: KickReason,
    },
    /// Users already deleted from the database (guests): close their sockets with `reason`
    /// and forget them.
    RemoveUsers {
        user_ids: Vec<String>,
        reason: KickReason,
    },
    /// The answer to [`Effect::CheckTransfer`].
    TransferChecked {
        conn: ConnId,
        id: Option<Number>,
        target: String,
        result: Result<(), CmdError>,
    },
    Delete,
    Shutdown,
}

struct ConnEntry {
    user_id: String,
    session: [u8; 32],
    out: Outbox,
}

/// Room name, owner and settings to store.
type RoomRecord = (String, String, RoomSettings);

/// Writes waiting for the persistence task. Every entry is a full snapshot, so only the
/// latest of each kind matters: a burst of changes (say, a hundred `queue.move`s) leaves
/// at most one pending write per kind, however slow the database is.
#[derive(Default)]
struct Pending {
    room: Option<RoomRecord>,
    /// Latest membership row per user, in first-change order.
    members: Vec<(String, StoredRole, PermOverrides, bool)>,
    queue: Option<Vec<Media>>,
    playback: Option<(String, i64)>,
    /// Guests to delete, after everything else of the batch.
    guests: Vec<String>,
    /// The actor is gone: write what is left, then stop.
    closed: bool,
}

impl Pending {
    fn is_empty(&self) -> bool {
        self.room.is_none()
            && self.members.is_empty()
            && self.queue.is_none()
            && self.playback.is_none()
            && self.guests.is_empty()
    }

    fn add(&mut self, op: PersistOp) {
        match op {
            PersistOp::Room {
                name,
                owner_id,
                settings,
            } => self.room = Some((name, owner_id, settings)),
            PersistOp::Member {
                user_id,
                role,
                overrides,
                banned,
            } => match self.members.iter_mut().find(|m| m.0 == user_id) {
                Some(m) => *m = (user_id, role, overrides, banned),
                None => self.members.push((user_id, role, overrides, banned)),
            },
            // Snapshotted by the actor once per batch (`Persister::queue`).
            PersistOp::Queue => {}
            PersistOp::DeleteGuest(user_id) => {
                self.members.retain(|m| m.0 != user_id);
                self.guests.push(user_id);
            }
        }
    }
}

/// The actor's side of the persistence slot. Dropping it lets the writer finish and stop.
struct Persister {
    shared: Arc<(Mutex<Pending>, Notify)>,
}

impl Persister {
    fn update(&self, f: impl FnOnce(&mut Pending)) {
        f(&mut self.shared.0.lock().expect("persist lock"));
        self.shared.1.notify_one();
    }
}

impl Drop for Persister {
    fn drop(&mut self) {
        self.update(|p| p.closed = true);
    }
}

struct Actor {
    state: RoomState,
    registry: Registry,
    generation: u64,
    live: Arc<LiveInfo>,
    me: mpsc::WeakSender<ActorMsg>,
    conns: HashMap<ConnId, ConnEntry>,
    persist: Persister,
    /// The queue changed since it was last handed to the persistence task.
    queue_dirty: bool,
    /// `seq` of the last playback seen, to detect changes.
    seen_seq: u64,
    playback_dirty: bool,
    last_flush: i64,
    empty_since: Option<i64>,
    deleted: bool,
    /// Seats granted to upgrades whose `Join` has not arrived yet: user → until.
    held_seats: HashMap<String, i64>,
    /// The connections changed since `live.access` was last published.
    presence_dirty: bool,
    /// The queue changed since `live.access` was last published.
    files_dirty: bool,
    /// Id of the media on air when `live.access` was last published.
    seen_media: Option<String>,
}

/// Spawns the actor (and its persistence task) and returns its mailbox.
pub fn spawn(
    registry: Registry,
    init: RoomInit,
    live: Arc<LiveInfo>,
    generation: u64,
) -> mpsc::Sender<ActorMsg> {
    let (tx, rx) = mpsc::channel(MAILBOX);
    let shared = Arc::new((Mutex::new(Pending::default()), Notify::new()));
    let room_id = init.id.clone();
    let state = RoomState::new(init);
    let now = util::now_ms();
    let mut actor = Actor {
        seen_seq: state.playback().seq,
        state,
        registry: registry.clone(),
        generation,
        live,
        me: tx.downgrade(),
        conns: HashMap::new(),
        persist: Persister {
            shared: shared.clone(),
        },
        queue_dirty: false,
        playback_dirty: false,
        last_flush: now,
        empty_since: Some(now),
        deleted: false,
        held_seats: HashMap::new(),
        presence_dirty: true,
        files_dirty: true,
        seen_media: None,
    };
    actor.publish_bans();
    actor.publish_live();
    registry
        .tasks()
        .spawn(persist_loop(registry.db().clone(), room_id, shared));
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
        // Nobody is connected any more: no file is served on this room's ground.
        let mut access = self.live.access.lock().expect("live lock");
        access.users.clear();
        access.files.clear();
        drop(access);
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
                calls,
                reply,
            } => {
                let user_id = user.id.clone();
                // The owner's terms first, so the `hello` carries the right permissions.
                let fx = self.state.set_calls(calls);
                self.apply(now, fx);
                self.held_seats.remove(&user_id);
                self.presence_dirty = true;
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
            ActorMsg::Admit {
                user_id,
                capacity,
                reply,
            } => {
                let _ = reply.send(self.admit(now, user_id, capacity));
            }
            ActorMsg::Leave { conn } => {
                self.presence_dirty = true;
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
            ActorMsg::FileSubtitles { file_id, subtitles } => {
                let fx = self.state.file_subtitles_changed(&file_id, &subtitles);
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
                    self.presence_dirty = true;
                    for c in &ended {
                        if let Some(e) = self.conns.remove(c) {
                            e.out.kick(reason);
                        }
                    }
                    let fx = self.state.disconnect(now, &ended);
                    self.apply(now, fx);
                }
            }
            ActorMsg::RemoveUsers { user_ids, reason } => {
                let fx = self.state.remove_users(&user_ids, reason);
                self.apply(now, fx);
            }
            ActorMsg::TransferChecked {
                conn,
                id,
                target,
                result,
            } => {
                let fx = self.state.transfer_checked(conn, id, &target, result);
                self.apply(now, fx);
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

    /// Grants a seat (see [`ActorMsg::Admit`]). A seat is one person, however many tabs;
    /// admins do not take one; the owner takes one but is never refused.
    fn admit(&mut self, now: i64, user_id: String, capacity: usize) -> bool {
        self.held_seats.retain(|_, until| *until > now);
        if self.state.is_online(&user_id) {
            return true;
        }
        let taken: HashSet<&String> = self
            .state
            .seated_users()
            .chain(self.held_seats.keys())
            .collect();
        let owner = user_id == self.state.owner_id();
        if !owner && !taken.contains(&user_id) && taken.len() >= capacity {
            return false;
        }
        self.held_seats.insert(user_id, now + SEAT_HOLD_MS);
        true
    }

    /// Carries out effects; connections that cannot keep up are dropped (they reconnect
    /// and get a fresh `hello`), which may produce further effects.
    fn apply(&mut self, now: i64, fx: Vec<Effect>) {
        // A ban counts from here on: it is published before anybody is told or kicked.
        if fx
            .iter()
            .any(|e| matches!(e, Effect::Persist(PersistOp::Member { .. })))
        {
            self.publish_bans();
        }
        let mut pending = fx;
        while !pending.is_empty() {
            let mut slow: Vec<ConnId> = Vec::new();
            for e in pending.drain(..) {
                self.apply_one(e, &mut slow);
            }
            for c in slow {
                self.presence_dirty = true;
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
                self.presence_dirty = true;
                for c in conns {
                    if let Some(e) = self.conns.remove(&c) {
                        e.out.kick(reason);
                    }
                }
            }
            Effect::Persist(PersistOp::Queue) => {
                self.queue_dirty = true;
                self.files_dirty = true;
            }
            Effect::Persist(op) => self.persist.update(|p| p.add(op)),
            Effect::Resolve {
                conn,
                user,
                id,
                request,
                mode,
            } => self.spawn_resolve(conn, user, id, request, mode),
            Effect::CallJoined {
                conn,
                user_id,
                peer_id,
                peers,
            } => {
                // Built per join: TURN credentials are short-lived and per user.
                let ice_servers = self
                    .registry
                    .calls()
                    .ice
                    .servers_for(&user_id, util::now_ms());
                let msg = ServerMsg::RtcJoined {
                    self_: peer_id,
                    peers,
                    ice_servers,
                };
                self.apply_one(Effect::Send(Target::Conns(vec![conn]), msg), slow);
            }
            Effect::CheckTransfer { conn, id, target } => {
                self.spawn_check_transfer(conn, id, target)
            }
        }
    }

    /// Production mode: whether `target` may own one more room (PRODUCTION §5.3), off the actor.
    fn spawn_check_transfer(&self, conn: ConnId, id: Option<Number>, target: String) {
        let me = self.me.clone();
        let db = self.registry.db().clone();
        let mode = self.registry.mode();
        self.registry.tasks().spawn(async move {
            let result = match transfer_allowed(&db, mode, &target).await {
                Ok(r) => r,
                Err(e) => {
                    tracing::error!(error = %e, "transfer check failed");
                    Err(CmdError::new(
                        ErrorCode::BadRequest,
                        "Could not check their plan. Try again.",
                    ))
                }
            };
            if let Some(tx) = me.upgrade() {
                let msg = ActorMsg::TransferChecked {
                    conn,
                    id,
                    target,
                    result,
                };
                let _ = tx.send(msg).await;
            }
        });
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
        // Only your own files can be added to a room (PRODUCTION §5.4).
        let production = self.registry.mode().is_production();
        let admin = self.state.is_admin(&user.id);
        self.registry.tasks().spawn(async move {
            let scope = match (production, admin) {
                (false, _) => Scope::ALL,
                (true, true) => Scope::own_and_shared(&user.id),
                (true, false) => Scope::own(&user.id),
            };
            let result = resolve_media(&db, &http, request, user.clone(), scope).await;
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
        if std::mem::take(&mut self.queue_dirty) {
            // One snapshot per batch of effects; it replaces any still-pending one.
            let queue = self.state.queue().to_vec();
            self.persist.update(|p| p.queue = Some(queue));
        }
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

    fn publish_bans(&self) {
        let banned = self.state.banned_users().cloned().collect();
        self.live.access.lock().expect("live lock").banned = banned;
    }

    fn publish_live(&mut self) {
        self.live
            .online
            .store(self.state.online_users(), Ordering::Relaxed);
        let np = self.state.playback().media.as_ref().map(NowPlaying::from);
        {
            let mut slot = self.live.now_playing.lock().expect("live lock");
            if *slot != np {
                *slot = np;
            }
        }
        // Ground (c) of the byte-serving rule: rebuilt only when it can have changed, so
        // playback commands cost nothing here.
        let media = self.state.playback().media.as_ref().map(|m| m.id.as_str());
        if media != self.seen_media.as_deref() {
            self.seen_media = media.map(str::to_owned);
            self.files_dirty = true;
        }
        if !(self.presence_dirty || self.files_dirty) {
            return;
        }
        let mut access = self.live.access.lock().expect("live lock");
        if std::mem::take(&mut self.presence_dirty) {
            access.users = self.conns.values().map(|e| e.user_id.clone()).collect();
            self.live
                .seated
                .store(self.state.seated_users().count(), Ordering::Relaxed);
        }
        if std::mem::take(&mut self.files_dirty) {
            access.files = self
                .state
                .playback()
                .media
                .iter()
                .chain(self.state.queue())
                .filter(|m| m.source == MediaSource::File)
                .filter_map(|m| m.ref_.clone())
                .collect();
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
        self.persist.update(|p| p.playback = Some((json, now)));
        self.playback_dirty = false;
        self.last_flush = now;
    }
}

/// Whether `user_id` may become the owner of one more room: admins always; a user with an
/// active plan that has room for one more (demo rooms not counted).
async fn transfer_allowed(
    db: &sqlx::SqlitePool,
    mode: crate::config::Mode,
    user_id: &str,
) -> sqlx::Result<Result<(), CmdError>> {
    let refuse = |m: &str| Ok(Err(CmdError::new(ErrorCode::Forbidden, m)));
    let Some((_, ent)) = crate::entitlements::of_user_id(db, mode, user_id).await? else {
        return refuse("That user no longer exists.");
    };
    let Some(max) = ent.max_rooms() else {
        return Ok(Ok(()));
    };
    if !ent.has_active_plan() {
        return refuse("They need an active plan to own a room.");
    }
    if crate::entitlements::rooms_owned(db, user_id).await? >= max {
        return refuse("Their plan has no room left for another room.");
    }
    Ok(Ok(()))
}

/// Turns a `queue.add` request into a queue entry.
async fn resolve_media(
    db: &sqlx::SqlitePool,
    http: &reqwest::Client,
    request: MediaRequest,
    added_by: UserRef,
    scope: Scope<'_>,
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
                subtitles: Vec::new(),
            })
        }
        MediaRequest::File(file_id) => {
            let file = library_lookup::ready_file(db, &file_id, scope)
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
                subtitles: file.subtitles,
            })
        }
    }
}

/// Writes one room's pending snapshots, one batch at a time, until the actor is gone.
async fn persist_loop(
    db: sqlx::SqlitePool,
    room_id: String,
    shared: Arc<(Mutex<Pending>, Notify)>,
) {
    loop {
        let batch = {
            let mut p = shared.0.lock().expect("persist lock");
            if p.is_empty() && p.closed {
                break;
            }
            let closed = p.closed;
            let batch = std::mem::take(&mut *p);
            p.closed = closed;
            batch
        };
        if batch.is_empty() {
            shared.1.notified().await;
            continue;
        }
        write_batch(&db, &room_id, batch).await;
    }
}

async fn write_batch(db: &sqlx::SqlitePool, room_id: &str, batch: Pending) {
    let mut results = Vec::new();
    if let Some((name, owner_id, settings)) = &batch.room {
        results.push(db::rooms::update(db, room_id, name, owner_id, settings).await);
    }
    for (user_id, role, overrides, banned) in &batch.members {
        let now = util::now_ms();
        let r = db::rooms::upsert_member(db, room_id, user_id, *role, overrides, *banned, now);
        results.push(r.await);
    }
    if let Some(items) = &batch.queue {
        results.push(db::rooms::save_queue(db, room_id, items).await);
    }
    if let Some((json, now)) = &batch.playback {
        results.push(db::rooms::save_playback(db, room_id, json, *now).await);
    }
    for user_id in &batch.guests {
        results.push(db::users::delete_guest(db, user_id).await.map(|_| ()));
    }
    for e in results.into_iter().filter_map(Result::err) {
        // Expected when the room or user was deleted concurrently.
        tracing::debug!(room = %room_id, error = %e, "room write skipped");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::users::{Caps, NewUser};
    use crate::room::protocol::MediaKind;

    fn item(n: usize) -> Media {
        Media {
            id: format!("m{n}"),
            source: MediaSource::Direct,
            kind: MediaKind::Video,
            url: format!("https://x.example/{n}.mp4"),
            ref_: None,
            title: format!("Item {n}"),
            thumbnail: None,
            duration: None,
            added_by: UserRef {
                id: "u1".into(),
                name: "Sam".into(),
                avatar_color: "#ffffff".into(),
                guest: false,
            },
            added_at: 1,
            subtitles: Vec::new(),
        }
    }

    fn member(user: &str, banned: bool) -> PersistOp {
        PersistOp::Member {
            user_id: user.into(),
            role: StoredRole::Member,
            overrides: PermOverrides::default(),
            banned,
        }
    }

    #[test]
    fn pending_writes_coalesce() {
        let mut p = Pending::default();
        assert!(p.is_empty());
        for i in 0..100 {
            p.add(PersistOp::Room {
                name: format!("n{i}"),
                owner_id: "u1".into(),
                settings: RoomSettings::default(),
            });
            p.add(member("alice", i % 2 == 1));
            p.add(member("bob", false));
        }
        assert_eq!(p.room.as_ref().unwrap().0, "n99");
        let users: Vec<(&str, bool)> = p.members.iter().map(|m| (m.0.as_str(), m.3)).collect();
        assert_eq!(users, [("alice", true), ("bob", false)]);
    }

    #[tokio::test]
    async fn a_burst_leaves_one_pending_queue_write() {
        let dir = tempfile::tempdir().unwrap();
        let db = db::connect(&dir.path().join("t.db")).await.unwrap();
        let user = NewUser {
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
        db::users::insert(&db, "u1", &user, 1).await.unwrap();
        let opts = db::rooms::NewRoomOpts::default();
        db::rooms::insert(&db, "r1", "Room", "u1", &RoomSettings::default(), 1, opts)
            .await
            .unwrap();

        let shared = Arc::new((Mutex::new(Pending::default()), Notify::new()));
        let persist = Persister {
            shared: shared.clone(),
        };
        // The writer is not running yet (a slow database): 200 changes pile up as one.
        let mut queue = Vec::new();
        for i in 0..200 {
            queue.push(item(i));
            queue.rotate_left(1);
            let snapshot = queue.clone();
            persist.update(|p| p.queue = Some(snapshot));
        }
        assert_eq!(shared.0.lock().unwrap().queue.as_ref().unwrap().len(), 200);

        let writer = tokio::spawn(persist_loop(db.clone(), "r1".into(), shared.clone()));
        drop(persist);
        tokio::time::timeout(Duration::from_secs(5), writer)
            .await
            .expect("writer stops once the actor is gone")
            .unwrap();
        let stored = db::rooms::queue(&db, "r1").await.unwrap();
        assert_eq!(stored, queue);
    }
}
