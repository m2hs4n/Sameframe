//! Room id → live actor. Actors are spawned lazily on first join and unload themselves
//! after being empty for a while.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use sqlx::SqlitePool;
use tokio::sync::mpsc;
use tokio_util::task::TaskTracker;

use super::actor::{self, ActorMsg, SessionFilter};
use super::protocol::{Media, MediaKind, MediaSource, Playback, RoomSettingsPatch, Subtitle};
use super::state::{RoomInit, RoomPolicy, UserBrief};
use crate::config::Mode;
use crate::db;
use crate::ice::IceConfig;
use crate::room::protocol::KickReason;
use crate::util;

/// `RoomInfo.nowPlaying`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NowPlaying {
    pub title: String,
    pub thumbnail: Option<String>,
    pub kind: MediaKind,
    /// A library file: its thumbnail is only for those who may load it (PRODUCTION §5.4).
    #[serde(skip)]
    pub library: bool,
}

impl From<&Media> for NowPlaying {
    fn from(m: &Media) -> Self {
        Self {
            title: m.title.clone(),
            thumbnail: m.thumbnail.clone(),
            kind: m.kind,
            library: m.source == MediaSource::File,
        }
    }
}

/// Live numbers published by an actor for cheap reads from REST handlers.
#[derive(Default)]
pub struct LiveInfo {
    pub online: AtomicUsize,
    /// Connected people who take a seat (admins do not; PRODUCTION §5.2).
    pub seated: AtomicUsize,
    pub now_playing: Mutex<Option<NowPlaying>>,
    /// Who is connected and which library files are on air or queued: ground (c) of the
    /// byte-serving rule (PRODUCTION §5.4), republished by the actor when either changes.
    pub access: Mutex<LiveAccess>,
}

#[derive(Debug, Default)]
pub struct LiveAccess {
    /// Users with at least one connection.
    pub users: HashSet<String>,
    /// Library file ids of the current media and the queue.
    pub files: HashSet<String>,
    /// Banned users. Published before the ban is announced, so nobody who has heard of it
    /// can get in while the database write is still on its way.
    pub banned: HashSet<String>,
}

#[derive(Clone)]
pub struct RoomHandle {
    pub tx: mpsc::Sender<ActorMsg>,
    pub live: Arc<LiveInfo>,
    generation: u64,
}

/// What rooms need to run their calls.
#[derive(Debug, Clone, Default)]
pub struct CallSettings {
    /// `SAMEFRAME_CALL_MAX`.
    pub max: usize,
    pub ice: IceConfig,
}

#[derive(Clone)]
pub struct Registry(Arc<Inner>);

struct Inner {
    db: SqlitePool,
    http: reqwest::Client,
    calls: CallSettings,
    mode: Mode,
    rooms: Mutex<HashMap<String, RoomHandle>>,
    /// Serialises loads so a room is never spawned twice.
    load_lock: tokio::sync::Mutex<()>,
    generation: AtomicU64,
    tasks: TaskTracker,
    shutting_down: AtomicBool,
}

impl Registry {
    pub fn new(db: SqlitePool, http: reqwest::Client, calls: CallSettings, mode: Mode) -> Self {
        Self(Arc::new(Inner {
            db,
            http,
            calls,
            mode,
            rooms: Mutex::new(HashMap::new()),
            load_lock: tokio::sync::Mutex::new(()),
            generation: AtomicU64::new(0),
            tasks: TaskTracker::new(),
            shutting_down: AtomicBool::new(false),
        }))
    }

    pub(super) fn db(&self) -> &SqlitePool {
        &self.0.db
    }
    pub(super) fn http(&self) -> &reqwest::Client {
        &self.0.http
    }
    pub(super) fn tasks(&self) -> &TaskTracker {
        &self.0.tasks
    }
    pub(super) fn calls(&self) -> &CallSettings {
        &self.0.calls
    }
    pub(super) fn mode(&self) -> Mode {
        self.0.mode
    }

    /// The handle of a running actor.
    pub fn get_live(&self, id: &str) -> Option<RoomHandle> {
        let map = self.0.rooms.lock().expect("registry lock");
        map.get(id).filter(|h| !h.tx.is_closed()).cloned()
    }

    /// The running actor, spawning it from the database if needed. `None` if the room
    /// does not exist.
    pub async fn get_or_load(&self, id: &str) -> anyhow::Result<Option<RoomHandle>> {
        if let Some(h) = self.get_live(id) {
            return Ok(Some(h));
        }
        let _guard = self.0.load_lock.lock().await;
        if let Some(h) = self.get_live(id) {
            return Ok(Some(h));
        }
        if self.0.shutting_down.load(Ordering::SeqCst) {
            anyhow::bail!("server is shutting down");
        }
        let policy = RoomPolicy {
            production: self.0.mode.is_production(),
            // Every join brings the owner's current terms (`ActorMsg::Join::calls`).
            calls: true,
            // Set from the row in `load`.
            demo: false,
        };
        let Some(init) = load(&self.0.db, id, self.0.calls.max, policy).await? else {
            return Ok(None);
        };
        let generation = self.0.generation.fetch_add(1, Ordering::Relaxed);
        let live = Arc::new(LiveInfo::default());
        let tx = actor::spawn(self.clone(), init, live.clone(), generation);
        let handle = RoomHandle {
            tx,
            live,
            generation,
        };
        self.0
            .rooms
            .lock()
            .expect("registry lock")
            .insert(id.to_owned(), handle.clone());
        Ok(Some(handle))
    }

    /// Called by an idle actor: unregisters it unless it was already replaced.
    pub(super) fn remove(&self, id: &str, generation: u64) {
        let mut map = self.0.rooms.lock().expect("registry lock");
        if map.get(id).is_some_and(|h| h.generation == generation) {
            map.remove(id);
        }
    }

    fn all_live(&self) -> Vec<RoomHandle> {
        self.0
            .rooms
            .lock()
            .expect("registry lock")
            .values()
            .cloned()
            .collect()
    }

    /// Whether `user_id` is connected to a live room that is playing or has queued the
    /// library file `file_id` (PRODUCTION §5.4, ground c). Memory only: one pass over the live
    /// rooms, two set lookups each.
    pub fn plays_file_for(&self, user_id: &str, file_id: &str) -> bool {
        let map = self.0.rooms.lock().expect("registry lock");
        map.values().filter(|h| !h.tx.is_closed()).any(|h| {
            let a = h.live.access.lock().expect("live lock");
            a.users.contains(user_id) && a.files.contains(file_id)
        })
    }

    /// Whether `user_id` is banned from a live room; `None` when it is not loaded (then the
    /// database is up to date).
    pub fn is_banned(&self, id: &str, user_id: &str) -> Option<bool> {
        let h = self.get_live(id)?;
        let access = h.live.access.lock().expect("live lock");
        Some(access.banned.contains(user_id))
    }

    /// `(seated people, whether user_id is connected)` of a live room.
    pub fn seats(&self, id: &str, user_id: &str) -> Option<(usize, bool)> {
        let h = self.get_live(id)?;
        let seated = h.live.seated.load(Ordering::Relaxed);
        let present = h
            .live
            .access
            .lock()
            .expect("live lock")
            .users
            .contains(user_id);
        Some((seated, present))
    }

    /// `(online users, now playing)` of a live room.
    pub fn live_info(&self, id: &str) -> Option<(usize, Option<NowPlaying>)> {
        let h = self.get_live(id)?;
        let online = h.live.online.load(Ordering::Relaxed);
        let np = h.live.now_playing.lock().expect("live lock").clone();
        Some((online, np))
    }

    /// Name/settings changed through REST (already persisted).
    pub async fn room_updated(
        &self,
        id: &str,
        name: Option<String>,
        settings: Option<RoomSettingsPatch>,
    ) {
        if let Some(h) = self.get_live(id) {
            let _ = h.tx.send(ActorMsg::RoomUpdated { name, settings }).await;
        }
    }

    /// The room was deleted: kick everyone and stop its actor.
    pub async fn room_deleted(&self, id: &str) {
        let handle = self.0.rooms.lock().expect("registry lock").remove(id);
        if let Some(h) = handle {
            let _ = h.tx.send(ActorMsg::Delete).await;
        }
    }

    /// Users of room `id` were deleted (guests): close their sockets and forget them.
    pub async fn remove_users(&self, id: &str, user_ids: Vec<String>, reason: KickReason) {
        if user_ids.is_empty() {
            return;
        }
        if let Some(h) = self.get_live(id) {
            let _ = h.tx.send(ActorMsg::RemoveUsers { user_ids, reason }).await;
        }
    }

    /// A user's profile or role changed.
    pub async fn user_updated(&self, user: UserBrief) {
        for h in self.all_live() {
            let _ = h.tx.send(ActorMsg::UserUpdated(user.clone())).await;
        }
    }

    /// A library file's subtitle tracks changed: rooms playing or queueing it update.
    pub async fn file_subtitles_changed(&self, file_id: String, subtitles: Vec<Subtitle>) {
        for h in self.all_live() {
            let _ =
                h.tx.send(ActorMsg::FileSubtitles {
                    file_id: file_id.clone(),
                    subtitles: subtitles.clone(),
                })
                .await;
        }
    }

    /// Closes a user's sockets in every room, e.g. when their sessions are revoked.
    pub async fn end_sessions(&self, user_id: &str, filter: SessionFilter, reason: KickReason) {
        for h in self.all_live() {
            let _ =
                h.tx.send(ActorMsg::EndSessions {
                    user_id: user_id.to_owned(),
                    filter,
                    reason,
                })
                .await;
        }
    }

    /// Graceful shutdown: every actor closes its sockets (1001) and flushes its state.
    pub async fn shutdown(&self, grace: Duration) {
        self.0.shutting_down.store(true, Ordering::SeqCst);
        for h in self.all_live() {
            let _ = h.tx.send(ActorMsg::Shutdown).await;
        }
        self.0.tasks.close();
        if tokio::time::timeout(grace, self.0.tasks.wait())
            .await
            .is_err()
        {
            tracing::warn!("rooms did not shut down in time");
        }
    }
}

/// Builds a room from the database. After a restart a room resumes paused where it was.
async fn load(
    db: &SqlitePool,
    id: &str,
    call_max: usize,
    policy: RoomPolicy,
) -> anyhow::Result<Option<RoomInit>> {
    let Some(row) = db::rooms::get(db, id).await? else {
        return Ok(None);
    };
    let roster = db::rooms::roster(db, id).await?;
    let mut queue = db::rooms::queue(db, id).await?;
    let now = util::now_ms();
    let mut playback = match row.playback_snapshot() {
        Some(p) => Playback {
            playing: false,
            at: now,
            ..p
        },
        None => Playback::idle(now),
    };
    // Library files may have gained or lost subtitle tracks since the snapshot.
    refresh_subtitles(db, playback.media.iter_mut().chain(queue.iter_mut())).await?;
    let policy = RoomPolicy {
        demo: row.demo,
        ..policy
    };
    Ok(Some(RoomInit {
        settings: row.settings(),
        id: row.id,
        name: row.name,
        owner_id: row.owner_id,
        playback,
        queue,
        roster,
        chat_id_prefix: format!("{}-", util::random_id(6)),
        call_max,
        new_peer_id: || util::random_id(12),
        policy,
    }))
}

/// Replaces the subtitle lists of library-file media with the database's current ones.
async fn refresh_subtitles(
    db: &SqlitePool,
    media: impl Iterator<Item = &mut Media>,
) -> sqlx::Result<()> {
    let files: Vec<&mut Media> = media
        .filter(|m| m.source == MediaSource::File && m.ref_.is_some())
        .collect();
    if files.is_empty() {
        return Ok(());
    }
    let ids: Vec<String> = files.iter().filter_map(|m| m.ref_.clone()).collect();
    let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
    let by_file = db::subtitles::for_files(db, &refs).await?;
    for m in files {
        let id = m.ref_.as_deref().unwrap_or_default();
        m.subtitles = by_file.get(id).cloned().unwrap_or_default();
    }
    Ok(())
}
