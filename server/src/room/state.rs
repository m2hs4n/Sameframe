//! The pure room state machine (ARCHITECTURE §5, PROTOCOL §3.3).
//!
//! No IO and no clock reads: every entry point receives `now` (server epoch ms) and
//! returns a list of [`Effect`]s for the actor to carry out. Everything here is
//! deterministic and unit-tested without sockets.
//!
//! The room's voice/video call (ARCHITECTURE §15, PROTOCOL §5) lives here too: who is in
//! it, on which connection, and the relay of their signalling. It is never persisted.

use std::collections::{HashMap, VecDeque};

use serde_json::Number;

use super::protocol::{
    AssignableRole, CallInfo, ChatKind, ChatMessage, ClientCmd, ErrorCode, KickReason, Media,
    MediaSource, Member, MemberStatus, PermOverrides, Perms, Playback, PlaybackCause, QueueMode,
    RoomBrief, RoomRole, RoomSettings, RoomSettingsPatch, RtcLeftReason, RtcPeer, SelfInfo,
    ServerMsg, SignalData, Subtitle, UserRef,
};
use crate::media::resolve::YOUTUBE_PLACEHOLDER_TITLE;

/// Lead-in for newly started media so every client can load before the clock hits 0.
pub const START_LEAD_MS: i64 = 1500;
/// Join/leave chat lines are debounced by this much so a page reload stays silent.
pub const PRESENCE_DEBOUNCE_MS: i64 = 3000;
/// Server-side end timer fires this long after the media should have ended.
pub const END_GRACE_MS: i64 = 2000;
/// An `ended` report is accepted once playback is within this many seconds of the end.
pub const ENDED_TOLERANCE_S: f64 = 3.0;
pub const PLAY_DEDUPE_S: f64 = 1.0;
pub const PAUSE_DEDUPE_S: f64 = 0.5;
pub const SEEK_DEDUPE_S: f64 = 0.5;
pub const QUEUE_CAP: usize = 500;
pub const CHAT_HISTORY: usize = 100;
pub const CHAT_MAX_CHARS: usize = 2000;
pub const ROOM_NAME_MAX_CHARS: usize = 60;
/// Longest title a player may report through `meta`.
pub const MEDIA_TITLE_MAX_CHARS: usize = 200;
pub const MIN_RATE: f64 = 0.25;
pub const MAX_RATE: f64 = 3.0;
/// How many recent `seq` bumps the stale-command rule remembers.
pub const SEQ_HISTORY: usize = 64;
/// WebSocket connections one user may hold in one room.
pub const MAX_CONNS_PER_USER: usize = 8;
/// Largest `rtc.signal.data` relayed, serialised (an SDP blob is a few KB).
pub const MAX_SIGNAL_BYTES: usize = 32 * 1024;
/// `rtc.join`s accepted per user (all connections together) within
/// [`CALL_REJOIN_WINDOW_MS`]; more are refused with `rate_limited`.
pub const CALL_REJOIN_MAX: usize = 6;
pub const CALL_REJOIN_WINDOW_MS: i64 = 10_000;
/// The reactions `react` accepts, in their canonical (broadcast) form.
pub const REACTIONS: [&str; 8] = [
    "\u{1F44D}",        // 👍
    "\u{2764}\u{FE0F}", // ❤️
    "\u{1F602}",        // 😂
    "\u{1F62E}",        // 😮
    "\u{1F622}",        // 😢
    "\u{1F44F}",        // 👏
    "\u{1F525}",        // 🔥
    "\u{1F389}",        // 🎉
];

/// The canonical form of an allowed reaction. Variation selectors (U+FE0F) are ignored
/// when comparing, so `❤` and `❤️` are the same reaction.
pub fn canonical_reaction(emoji: &str) -> Option<&'static str> {
    let bare = |s: &str| s.chars().filter(|&c| c != '\u{FE0F}').collect::<String>();
    let wanted = bare(emoji);
    REACTIONS.into_iter().find(|r| bare(r) == wanted)
}

pub type ConnId = u64;

/// What the room knows about a user: enough to render them and decide permissions.
#[derive(Debug, Clone, PartialEq)]
pub struct UserBrief {
    pub id: String,
    pub name: String,
    pub avatar_color: String,
    pub is_admin: bool,
    /// A guest without an account (PRODUCTION §3.3).
    pub guest: bool,
}

impl UserBrief {
    pub fn to_ref(&self) -> UserRef {
        UserRef {
            id: self.id.clone(),
            name: self.name.clone(),
            avatar_color: self.avatar_color.clone(),
            guest: self.guest,
        }
    }
}

/// Role stored in `room_members` (the owner is identified by `rooms.owner_id`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoredRole {
    Moderator,
    Member,
}

impl StoredRole {
    pub fn as_str(self) -> &'static str {
        match self {
            StoredRole::Moderator => "moderator",
            StoredRole::Member => "member",
        }
    }
}

/// A known member of the room (online or not), mirrored from `room_members`.
#[derive(Debug, Clone, PartialEq)]
pub struct MemberRecord {
    pub user: UserBrief,
    pub role: StoredRole,
    pub overrides: PermOverrides,
    pub banned: bool,
}

/// What the server's terms allow in a room (PRODUCTION §5.3); not changed by its members.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoomPolicy {
    /// Production mode: `listed` is forced off.
    pub production: bool,
    /// Calls are available (the owner's plan includes them). Without, nobody's effective
    /// `call` permission is true.
    pub calls: bool,
    /// A demo room (PRODUCTION §6): the queue is locked for everyone, the owner included; the
    /// name, the public link and the ownership are fixed.
    pub demo: bool,
}

impl Default for RoomPolicy {
    fn default() -> Self {
        Self {
            production: false,
            calls: true,
            demo: false,
        }
    }
}

/// Everything needed to construct a room, as loaded from the database.
#[derive(Debug, Clone)]
pub struct RoomInit {
    pub id: String,
    pub name: String,
    pub owner_id: String,
    pub settings: RoomSettings,
    pub playback: Playback,
    pub queue: Vec<Media>,
    pub roster: Vec<MemberRecord>,
    /// Prefix that makes chat ids unique across actor incarnations.
    pub chat_id_prefix: String,
    /// `SAMEFRAME_CALL_MAX`: participants the call holds.
    pub call_max: usize,
    /// Makes a fresh, unguessable peer id for each call session.
    pub new_peer_id: fn() -> String,
    pub policy: RoomPolicy,
}

/// Where a message goes.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    All,
    AllExcept(ConnId),
    Conns(Vec<ConnId>),
}

/// Writes the actor performs on its persistence task.
#[derive(Debug, Clone, PartialEq)]
pub enum PersistOp {
    /// The queue changed: store the current one (the actor snapshots it once per batch).
    Queue,
    /// Name, owner and settings of the room.
    Room {
        name: String,
        owner_id: String,
        settings: RoomSettings,
    },
    /// Upsert a membership row and touch its `last_seen_at`.
    Member {
        user_id: String,
        role: StoredRole,
        overrides: PermOverrides,
        banned: bool,
    },
    /// A guest was kicked or banned: delete them (PRODUCTION §3.3). Their session and
    /// membership go with the user row.
    DeleteGuest(String),
}

/// What to resolve for a `queue.add`.
#[derive(Debug, Clone, PartialEq)]
pub enum MediaRequest {
    Url(String),
    File(String),
}

/// A command-level failure reported to the sender as `error`.
#[derive(Debug, Clone, PartialEq)]
pub struct CmdError {
    pub code: ErrorCode,
    pub message: String,
}

impl CmdError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
    fn forbidden(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Forbidden, message)
    }
    fn bad_request(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::BadRequest, message)
    }
    fn not_found(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::NotFound, message)
    }
}

// `Send` dominates in practice and effects are short-lived, so boxing the message
// would only add an allocation per broadcast.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Send(Target, ServerMsg),
    /// Send `kicked` to these connections and close them. They have already been removed
    /// from the state.
    Kick {
        conns: Vec<ConnId>,
        reason: KickReason,
    },
    Persist(PersistOp),
    /// Resolve media asynchronously, then feed the result to [`RoomState::queue_resolved`].
    Resolve {
        conn: ConnId,
        user: UserRef,
        id: Option<Number>,
        request: MediaRequest,
        mode: QueueMode,
    },
    /// Send `rtc.joined` to `conn`. The actor adds the ICE servers (with TURN credentials
    /// for `user_id` minted now), which need the clock and the configuration.
    CallJoined {
        conn: ConnId,
        user_id: String,
        peer_id: String,
        peers: Vec<RtcPeer>,
    },
    /// Production mode: check that `target`'s plan has room for one more room, then feed the
    /// answer to [`RoomState::transfer_checked`] (PRODUCTION §5.3).
    CheckTransfer {
        conn: ConnId,
        id: Option<Number>,
        target: String,
    },
}

/// Who caused a `playback.seq` bump; decides which commands it makes stale.
#[derive(Debug, Clone, PartialEq)]
enum SeqOrigin {
    /// An accepted play/pause/seek/rate from this user: stale for everyone else only.
    User(String),
    /// Media change, stop, unload, auto-advance or end of media: stale for everyone.
    Barrier,
    /// Duration filled in by `meta`: never makes anything stale.
    Neutral,
}

/// One user's place in the room's call.
#[derive(Debug, Clone)]
struct CallSession {
    peer_id: String,
    /// The connection that joined; only it may signal, change state or leave.
    conn: ConnId,
    audio: bool,
    video: bool,
    /// Join order, for a stable participant list.
    since: u64,
}

#[derive(Debug, Clone)]
struct Presence {
    connections: u32,
    status: MemberStatus,
    /// Order of arrival, used for a stable member ordering.
    since: u64,
}

/// Result of a join attempt.
#[derive(Debug, PartialEq)]
pub enum JoinOutcome {
    Accepted(Vec<Effect>),
    /// The user is banned; the effects contain the `kicked` message.
    Refused(Vec<Effect>),
}

#[derive(Debug)]
pub struct RoomState {
    id: String,
    name: String,
    owner_id: String,
    settings: RoomSettings,
    playback: Playback,
    /// The last [`SEQ_HISTORY`] bumps as `(seq after the bump, origin)`, oldest first and
    /// contiguous. Starts empty, so a restored `seq` acts as a barrier.
    seq_history: VecDeque<(u64, SeqOrigin)>,
    queue: Vec<Media>,
    /// The current media played to its end and nothing followed.
    finished: bool,
    roster: HashMap<String, MemberRecord>,
    conns: HashMap<ConnId, String>,
    online: HashMap<String, Presence>,
    arrivals: u64,
    pending_leaves: HashMap<String, (i64, UserRef)>,
    chat: VecDeque<ChatMessage>,
    chat_id_prefix: String,
    chat_counter: u64,
    /// Call participants by user id (one session per user).
    call: HashMap<String, CallSession>,
    call_max: usize,
    call_joins: u64,
    /// Times of each user's recently accepted `rtc.join`s, oldest first (re-join cool-down).
    call_join_times: HashMap<String, VecDeque<i64>>,
    new_peer_id: fn() -> String,
    policy: RoomPolicy,
}

type CmdResult = Result<Vec<Effect>, CmdError>;

impl RoomState {
    pub fn new(init: RoomInit) -> Self {
        let mut settings = init.settings;
        if init.policy.production {
            settings.listed = false;
        }
        Self {
            id: init.id,
            name: init.name,
            owner_id: init.owner_id,
            settings,
            playback: init.playback,
            seq_history: VecDeque::with_capacity(SEQ_HISTORY),
            queue: init.queue,
            finished: false,
            roster: init
                .roster
                .into_iter()
                .map(|m| (m.user.id.clone(), m))
                .collect(),
            conns: HashMap::new(),
            online: HashMap::new(),
            arrivals: 0,
            pending_leaves: HashMap::new(),
            chat: VecDeque::with_capacity(CHAT_HISTORY),
            chat_id_prefix: init.chat_id_prefix,
            chat_counter: 0,
            call: HashMap::new(),
            call_max: init.call_max,
            call_joins: 0,
            call_join_times: HashMap::new(),
            new_peer_id: init.new_peer_id,
            policy: init.policy,
        }
    }

    // ------------------------------------------------------------------ accessors

    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn playback(&self) -> &Playback {
        &self.playback
    }
    pub fn queue(&self) -> &[Media] {
        &self.queue
    }
    pub fn settings(&self) -> RoomSettings {
        self.settings
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn owner_id(&self) -> &str {
        &self.owner_id
    }
    /// Number of distinct users connected right now.
    pub fn online_users(&self) -> usize {
        self.online.len()
    }
    /// Whether `user_id` has a connection here.
    pub fn is_online(&self, user_id: &str) -> bool {
        self.online.contains_key(user_id)
    }
    /// Connected people who take a seat (PRODUCTION §5.2): everyone but admins.
    pub fn seated_users(&self) -> impl Iterator<Item = &String> {
        self.online.keys().filter(|u| !self.is_admin(u))
    }
    pub fn banned_users(&self) -> impl Iterator<Item = &String> {
        self.roster
            .iter()
            .filter(|(_, m)| m.banned)
            .map(|(id, _)| id)
    }
    pub fn policy(&self) -> RoomPolicy {
        self.policy
    }
    pub fn connection_count(&self) -> usize {
        self.conns.len()
    }
    pub fn user_of(&self, conn: ConnId) -> Option<&str> {
        self.conns.get(&conn).map(String::as_str)
    }
    /// Connections belonging to a user.
    pub fn conns_of(&self, user_id: &str) -> Vec<ConnId> {
        let mut v: Vec<ConnId> = self
            .conns
            .iter()
            .filter(|(_, u)| u.as_str() == user_id)
            .map(|(c, _)| *c)
            .collect();
        v.sort_unstable();
        v
    }

    /// Media position the room should be at, at server time `now` (unclamped).
    pub fn expected(&self, now: i64) -> f64 {
        let p = &self.playback;
        if p.playing {
            p.position + (now - p.at) as f64 / 1000.0 * p.rate
        } else {
            p.position
        }
    }

    fn duration(&self) -> Option<f64> {
        self.playback.media.as_ref().and_then(|m| m.duration)
    }

    fn clamp_position(&self, pos: f64) -> f64 {
        let pos = pos.max(0.0);
        match self.duration() {
            Some(d) => pos.min(d),
            None => pos,
        }
    }

    /// The playback to store for a restart: paused at the current expected position.
    pub fn resume_snapshot(&self, now: i64) -> Playback {
        let mut p = self.playback.clone();
        p.position = self.clamp_position(self.expected(now));
        p.playing = false;
        p.at = now;
        p
    }

    /// The earliest time at which [`RoomState::tick`] has work to do.
    pub fn next_deadline(&self) -> Option<i64> {
        let leave = self.pending_leaves.values().map(|(t, _)| *t).min();
        match (leave, self.end_deadline()) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// When the server's own end timer fires: `duration + 2 s` of playback.
    fn end_deadline(&self) -> Option<i64> {
        let p = &self.playback;
        if !p.playing || self.finished {
            return None;
        }
        let d = p.media.as_ref()?.duration?;
        let remaining_ms = ((d - p.position).max(0.0) / p.rate * 1000.0).ceil() as i64;
        Some(p.at + remaining_ms + END_GRACE_MS)
    }

    // ------------------------------------------------------------------ roles & perms

    pub fn is_admin(&self, user_id: &str) -> bool {
        self.roster.get(user_id).is_some_and(|m| m.user.is_admin)
    }

    pub fn role_of(&self, user_id: &str) -> RoomRole {
        if user_id == self.owner_id {
            return RoomRole::Owner;
        }
        match self.roster.get(user_id).map(|m| m.role) {
            Some(StoredRole::Moderator) => RoomRole::Moderator,
            _ => RoomRole::Member,
        }
    }

    /// Owner, moderators and admins.
    fn is_privileged(&self, user_id: &str) -> bool {
        self.is_admin(user_id) || self.role_of(user_id) != RoomRole::Member
    }

    /// Owner or admin.
    fn is_owner_like(&self, user_id: &str) -> bool {
        self.is_admin(user_id) || self.role_of(user_id) == RoomRole::Owner
    }

    /// Whether `user_id` is a guest (PRODUCTION §3.3).
    pub fn is_guest(&self, user_id: &str) -> bool {
        self.roster.get(user_id).is_some_and(|m| m.user.guest)
    }

    /// Effective permissions; `call` is never true when the room's policy has no calls, and
    /// `queue` never in a demo room. A guest's `control` and `queue` default to off whatever
    /// the room's defaults are; the owner's overrides apply to guests as to anyone.
    pub fn perms_of(&self, user_id: &str) -> Perms {
        let calls = self.policy.calls;
        let queue = !self.policy.demo;
        if self.is_privileged(user_id) {
            return Perms {
                call: calls,
                queue,
                ..Perms::ALL
            };
        }
        let rec = self.roster.get(user_id);
        let o = rec.map(|m| m.overrides).unwrap_or_default();
        let guest = rec.is_some_and(|m| m.user.guest);
        let s = &self.settings;
        Perms {
            control: o.control.unwrap_or(s.default_control && !guest),
            queue: queue && o.queue.unwrap_or(s.default_queue && !guest),
            chat: o.chat.unwrap_or(s.default_chat),
            call: calls && o.call.unwrap_or(s.default_call),
        }
    }

    fn self_info(&self, user_id: &str) -> SelfInfo {
        SelfInfo {
            user_id: user_id.to_owned(),
            role: self.role_of(user_id),
            is_admin: self.is_admin(user_id),
            perms: self.perms_of(user_id),
        }
    }

    pub fn room_brief(&self) -> RoomBrief {
        RoomBrief {
            id: self.id.clone(),
            name: self.name.clone(),
            owner_id: self.owner_id.clone(),
            settings: self.settings,
        }
    }

    /// Connected users, owner first, then moderators, then members by arrival.
    pub fn members(&self) -> Vec<Member> {
        let mut list: Vec<(&String, &Presence)> = self.online.iter().collect();
        list.sort_by_key(|(uid, p)| (self.role_of(uid), p.since));
        list.into_iter()
            .filter_map(|(uid, p)| {
                let rec = self.roster.get(uid)?;
                Some(Member {
                    user: rec.user.to_ref(),
                    role: self.role_of(uid),
                    is_admin: rec.user.is_admin,
                    perms: self.perms_of(uid),
                    overrides: rec.overrides,
                    status: p.status,
                    connections: p.connections,
                })
            })
            .collect()
    }

    fn bans(&self) -> Vec<UserRef> {
        let mut v: Vec<UserRef> = self
            .roster
            .values()
            .filter(|m| m.banned)
            .map(|m| m.user.to_ref())
            .collect();
        v.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        v
    }

    fn privileged_conns(&self) -> Vec<ConnId> {
        let mut v: Vec<ConnId> = self
            .conns
            .iter()
            .filter(|(_, u)| self.is_privileged(u))
            .map(|(c, _)| *c)
            .collect();
        v.sort_unstable();
        v
    }

    pub fn hello(&self, user_id: &str, now: i64) -> ServerMsg {
        ServerMsg::Hello {
            self_: self.self_info(user_id),
            room: self.room_brief(),
            members: self.members(),
            playback: self.playback.clone(),
            queue: self.queue.clone(),
            chat: self.chat.iter().cloned().collect(),
            bans: if self.is_privileged(user_id) {
                self.bans()
            } else {
                Vec::new()
            },
            call: CallInfo {
                peers: self.call_peers(),
                max: self.call_max,
            },
            now,
        }
    }

    /// Everyone in the call, in join order.
    pub fn call_peers(&self) -> Vec<RtcPeer> {
        let mut list: Vec<(&String, &CallSession)> = self.call.iter().collect();
        list.sort_by_key(|(_, s)| s.since);
        list.into_iter()
            .map(|(uid, s)| self.rtc_peer(uid, s))
            .collect()
    }

    fn rtc_peer(&self, user_id: &str, s: &CallSession) -> RtcPeer {
        let user = match self.roster.get(user_id) {
            Some(m) => m.user.to_ref(),
            None => UserRef {
                id: user_id.to_owned(),
                name: "Someone".into(),
                avatar_color: String::new(),
                guest: false,
            },
        };
        RtcPeer {
            peer_id: s.peer_id.clone(),
            user,
            audio: s.audio,
            video: s.video,
        }
    }

    // ------------------------------------------------------------------ effect helpers

    fn members_msg(&self) -> Effect {
        Effect::Send(
            Target::All,
            ServerMsg::Members {
                members: self.members(),
            },
        )
    }

    fn queue_msg(&self) -> Effect {
        Effect::Send(
            Target::All,
            ServerMsg::Queue {
                queue: self.queue.clone(),
            },
        )
    }

    fn playback_msg(&self, by: Option<&str>, cause: PlaybackCause) -> Effect {
        Effect::Send(
            Target::All,
            ServerMsg::Playback {
                playback: self.playback.clone(),
                by: by.map(str::to_owned),
                cause,
            },
        )
    }

    fn bans_msg(&self) -> Effect {
        Effect::Send(
            Target::Conns(self.privileged_conns()),
            ServerMsg::Bans { bans: self.bans() },
        )
    }

    fn self_msg(&self, user_id: &str) -> Option<Effect> {
        let conns = self.conns_of(user_id);
        (!conns.is_empty()).then(|| {
            Effect::Send(
                Target::Conns(conns),
                ServerMsg::SelfChanged {
                    self_: self.self_info(user_id),
                },
            )
        })
    }

    fn persist_queue(&self) -> Effect {
        Effect::Persist(PersistOp::Queue)
    }

    fn persist_room(&self) -> Effect {
        Effect::Persist(PersistOp::Room {
            name: self.name.clone(),
            owner_id: self.owner_id.clone(),
            settings: self.settings,
        })
    }

    fn persist_member(&self, user_id: &str) -> Option<Effect> {
        let m = self.roster.get(user_id)?;
        Some(Effect::Persist(PersistOp::Member {
            user_id: user_id.to_owned(),
            role: m.role,
            overrides: m.overrides,
            banned: m.banned,
        }))
    }

    fn next_chat_id(&mut self) -> String {
        self.chat_counter += 1;
        format!("{}{}", self.chat_id_prefix, self.chat_counter)
    }

    fn push_chat(&mut self, msg: ChatMessage) -> Effect {
        if self.chat.len() == CHAT_HISTORY {
            self.chat.pop_front();
        }
        self.chat.push_back(msg.clone());
        Effect::Send(Target::All, ServerMsg::Chat { message: msg })
    }

    fn system_line(&mut self, now: i64, text: String) -> Effect {
        let msg = ChatMessage {
            id: self.next_chat_id(),
            kind: ChatKind::System,
            user: None,
            text,
            at: now,
        };
        self.push_chat(msg)
    }

    fn name_of(&self, user_id: &str) -> String {
        self.roster
            .get(user_id)
            .map(|m| m.user.name.clone())
            .unwrap_or_else(|| "Someone".into())
    }

    fn error(conn: ConnId, id: Option<Number>, e: CmdError) -> Effect {
        Effect::Send(
            Target::Conns(vec![conn]),
            ServerMsg::Error {
                code: e.code,
                message: e.message,
                re: id,
            },
        )
    }

    // ------------------------------------------------------------------ presence

    /// A connection joins. Banned users are refused (the REST upgrade check covers this
    /// too; this guards the race with a ban issued while the upgrade was in flight).
    pub fn join(&mut self, now: i64, conn: ConnId, user: UserBrief) -> JoinOutcome {
        let uid = user.id.clone();
        let rec = self
            .roster
            .entry(uid.clone())
            .or_insert_with(|| MemberRecord {
                user: user.clone(),
                role: StoredRole::Member,
                overrides: PermOverrides::default(),
                banned: false,
            });
        rec.user = user;
        if rec.banned {
            return JoinOutcome::Refused(vec![Effect::Kick {
                conns: vec![conn],
                reason: KickReason::Ban,
            }]);
        }

        let mut fx = Vec::new();
        // At most MAX_CONNS_PER_USER sockets per user: the oldest one (ids only grow)
        // makes way, silently as far as the room is concerned.
        let mine = self.conns_of(&uid);
        if mine.len() >= MAX_CONNS_PER_USER {
            let excess = &mine[..=mine.len() - MAX_CONNS_PER_USER];
            for c in excess {
                self.conns.remove(c);
            }
            if let Some(p) = self.online.get_mut(&uid) {
                p.connections -= excess.len() as u32;
            }
            fx.push(Effect::Kick {
                conns: excess.to_vec(),
                reason: KickReason::TooManyConnections,
            });
            for c in excess {
                fx.extend(self.end_call_on_conn(*c));
            }
        }

        self.conns.insert(conn, uid.clone());
        let first = match self.online.get_mut(&uid) {
            Some(p) => {
                p.connections += 1;
                false
            }
            None => {
                self.arrivals += 1;
                self.online.insert(
                    uid.clone(),
                    Presence {
                        connections: 1,
                        status: MemberStatus::Idle,
                        since: self.arrivals,
                    },
                );
                true
            }
        };

        fx.push(Effect::Send(
            Target::Conns(vec![conn]),
            self.hello(&uid, now),
        ));
        fx.push(Effect::Send(
            Target::AllExcept(conn),
            ServerMsg::Members {
                members: self.members(),
            },
        ));
        if first && self.pending_leaves.remove(&uid).is_none() {
            let line = format!("{} joined", self.name_of(&uid));
            fx.push(self.system_line(now, line));
        }
        fx.extend(self.persist_member(&uid));
        JoinOutcome::Accepted(fx)
    }

    /// A connection went away (socket closed, dropped as slow, or disconnected by an
    /// account change). Unknown connections are ignored.
    pub fn leave(&mut self, now: i64, conn: ConnId) -> Vec<Effect> {
        let Some(uid) = self.conns.remove(&conn) else {
            return Vec::new();
        };
        let mut fx = self.end_call_on_conn(conn);
        let last = match self.online.get_mut(&uid) {
            Some(p) if p.connections > 1 => {
                p.connections -= 1;
                false
            }
            _ => {
                self.online.remove(&uid);
                true
            }
        };
        if last {
            let who = self
                .roster
                .get(&uid)
                .map(|m| m.user.to_ref())
                .unwrap_or_else(|| UserRef {
                    id: uid.clone(),
                    name: "Someone".into(),
                    avatar_color: String::new(),
                    guest: false,
                });
            self.pending_leaves
                .insert(uid.clone(), (now + PRESENCE_DEBOUNCE_MS, who));
            fx.extend(self.persist_member(&uid));
        }
        fx.push(self.members_msg());
        fx
    }

    /// Removes every connection of `user_id` and returns their ids (no chat line).
    fn drop_user(&mut self, user_id: &str) -> Vec<ConnId> {
        let conns = self.conns_of(user_id);
        for c in &conns {
            self.conns.remove(c);
        }
        self.online.remove(user_id);
        self.pending_leaves.remove(user_id);
        conns
    }

    /// Timer work: debounced leave lines and the server-side end timer.
    pub fn tick(&mut self, now: i64) -> Vec<Effect> {
        let mut fx = Vec::new();
        let mut due: Vec<(String, i64, String)> = self
            .pending_leaves
            .iter()
            .filter(|(_, (t, _))| *t <= now)
            .map(|(u, (t, r))| (u.clone(), *t, r.name.clone()))
            .collect();
        due.sort_by_key(|(_, t, _)| *t);
        for (uid, _, name) in due {
            self.pending_leaves.remove(&uid);
            fx.push(self.system_line(now, format!("{name} left")));
        }
        if self.end_deadline().is_some_and(|d| d <= now) {
            fx.extend(self.finish_media(now));
        }
        fx
    }

    /// A profile/role change of a user (from REST). Refreshes how they are shown.
    pub fn user_updated(&mut self, user: UserBrief) -> Vec<Effect> {
        let Some(rec) = self.roster.get_mut(&user.id) else {
            return Vec::new();
        };
        if rec.user == user {
            return Vec::new();
        }
        let uid = user.id.clone();
        rec.user = user;
        if !self.online.contains_key(&uid) {
            return Vec::new();
        }
        let mut fx = vec![self.members_msg()];
        fx.extend(self.self_msg(&uid));
        // An admin who lost the role may have lost `call` with it.
        fx.extend(self.enforce_call_perms());
        fx
    }

    /// Close every connection of a user (account disabled, signed out…). `conns` limits
    /// the set when only some sessions ended. The actor sends the `kicked` message.
    pub fn disconnect(&mut self, now: i64, conns: &[ConnId]) -> Vec<Effect> {
        let mut fx = Vec::new();
        for c in conns {
            fx.extend(self.leave(now, *c));
        }
        // Coalesce: only the last members broadcast matters.
        let last_members = fx
            .iter()
            .rposition(|e| matches!(e, Effect::Send(_, ServerMsg::Members { .. })));
        let mut i = 0;
        fx.retain(|e| {
            let keep =
                !matches!(e, Effect::Send(_, ServerMsg::Members { .. })) || Some(i) == last_members;
            i += 1;
            keep
        });
        fx
    }

    /// Users deleted elsewhere (guests: link switched off or reset, session ended, cleanup):
    /// their connections are closed with `reason` and the room forgets them.
    pub fn remove_users(&mut self, user_ids: &[String], reason: KickReason) -> Vec<Effect> {
        let mut fx = Vec::new();
        let mut was_online = false;
        for uid in user_ids {
            was_online |= self.online.contains_key(uid);
            let conns = self.drop_user(uid);
            if !conns.is_empty() {
                fx.push(Effect::Kick { conns, reason });
            }
            fx.extend(self.end_call(uid, None));
            self.roster.remove(uid);
            self.call_join_times.remove(uid);
        }
        if was_online {
            fx.push(self.members_msg());
        }
        fx
    }

    /// A library file's subtitle tracks changed (through REST or a download). The current
    /// media and queued entries of that file take the new list; clients get a `playback`
    /// (cause `media`) and/or `queue` broadcast.
    pub fn file_subtitles_changed(&mut self, file_id: &str, subtitles: &[Subtitle]) -> Vec<Effect> {
        let stale = |m: &Media| {
            m.source == MediaSource::File
                && m.ref_.as_deref() == Some(file_id)
                && m.subtitles != subtitles
        };
        let mut fx = Vec::new();
        if let Some(m) = self.playback.media.as_mut().filter(|m| stale(m)) {
            m.subtitles = subtitles.to_vec();
            self.bump_seq(SeqOrigin::Neutral);
            fx.push(self.playback_msg(None, PlaybackCause::Media));
        }
        let mut queue_changed = false;
        for m in self.queue.iter_mut().filter(|m| stale(m)) {
            m.subtitles = subtitles.to_vec();
            queue_changed = true;
        }
        if queue_changed {
            fx.push(self.queue_msg());
            fx.push(self.persist_queue());
        }
        fx
    }

    /// Name/settings changed through REST (already persisted by the handler).
    pub fn external_update(
        &mut self,
        name: Option<String>,
        settings: Option<RoomSettingsPatch>,
    ) -> Vec<Effect> {
        self.update_room(name, settings)
    }

    /// The owner's plan changed what the room allows (evaluated when somebody joins,
    /// PRODUCTION §5.3): `call` follows, and participants who lost it leave the call.
    pub fn set_calls(&mut self, calls: bool) -> Vec<Effect> {
        if self.policy.calls == calls {
            return Vec::new();
        }
        let before = self.perms_snapshot();
        self.policy.calls = calls;
        let mut fx = vec![self.members_msg()];
        fx.extend(self.perm_changes(&before));
        fx.extend(self.enforce_call_perms());
        fx
    }

    fn perms_snapshot(&self) -> Vec<(String, Perms)> {
        self.online
            .keys()
            .map(|u| (u.clone(), self.perms_of(u)))
            .collect()
    }

    /// `self` messages to the online users whose permissions differ from `before`.
    fn perm_changes(&self, before: &[(String, Perms)]) -> Vec<Effect> {
        let mut changed: Vec<&String> = before
            .iter()
            .filter(|(u, p)| self.perms_of(u) != *p)
            .map(|(u, _)| u)
            .collect();
        changed.sort();
        changed
            .into_iter()
            .filter_map(|u| self.self_msg(u))
            .collect()
    }

    fn update_room(
        &mut self,
        name: Option<String>,
        settings: Option<RoomSettingsPatch>,
    ) -> Vec<Effect> {
        let before = self.perms_snapshot();
        if let Some(n) = name {
            self.name = n;
        }
        if let Some(s) = settings {
            self.settings.apply(&s);
            if self.policy.production {
                self.settings.listed = false;
            }
        }
        let mut fx = vec![
            Effect::Send(
                Target::All,
                ServerMsg::Room {
                    room: self.room_brief(),
                },
            ),
            self.members_msg(),
        ];
        fx.extend(self.perm_changes(&before));
        fx.extend(self.enforce_call_perms());
        fx
    }

    // ------------------------------------------------------------------ commands

    /// Applies one client command from connection `conn`.
    pub fn command(
        &mut self,
        now: i64,
        conn: ConnId,
        id: Option<Number>,
        cmd: ClientCmd,
    ) -> Vec<Effect> {
        let Some(uid) = self.conns.get(&conn).cloned() else {
            return Vec::new();
        };
        let res = match cmd {
            ClientCmd::Ping { .. } => Ok(Vec::new()),
            ClientCmd::Play { position, seq } => {
                self.playback_cmd(now, &uid, PlaybackCmd::Play(position), seq)
            }
            ClientCmd::Pause { position, seq } => {
                self.playback_cmd(now, &uid, PlaybackCmd::Pause(position), seq)
            }
            ClientCmd::Seek { position, seq } => {
                self.playback_cmd(now, &uid, PlaybackCmd::Seek(position), seq)
            }
            ClientCmd::Rate { rate, seq } => {
                self.playback_cmd(now, &uid, PlaybackCmd::Rate(rate), seq)
            }
            ClientCmd::Status { status } => Ok(self.set_status(&uid, status.into())),
            ClientCmd::Ended { media_id } => Ok(self.report_ended(now, &media_id)),
            ClientCmd::Meta {
                media_id,
                duration,
                title,
            } => self.report_meta(&uid, &media_id, duration, title.as_deref()),
            ClientCmd::QueueAdd { url, file_id, mode } => {
                self.queue_add(conn, &uid, id.clone(), url, file_id, mode)
            }
            ClientCmd::QueueRemove { item_id } => self.queue_remove(&uid, &item_id),
            ClientCmd::QueueMove { item_id, to_index } => self.queue_move(&uid, &item_id, to_index),
            ClientCmd::QueuePlay { item_id } => self.queue_play(now, &uid, &item_id),
            ClientCmd::QueueNext => self.queue_next(now, &uid),
            ClientCmd::QueueClear => self.queue_clear(now, &uid),
            ClientCmd::Stop => self.stop(now, &uid),
            ClientCmd::Chat { text } => self.chat(now, &uid, &text),
            ClientCmd::MemberKick { user_id } => self.kick(now, &uid, &user_id, false),
            ClientCmd::MemberBan { user_id } => self.kick(now, &uid, &user_id, true),
            ClientCmd::MemberUnban { user_id } => self.unban(&uid, &user_id),
            ClientCmd::MemberPerms { user_id, overrides } => {
                self.require_privileged(&uid).and_then(|()| {
                    self.check_target(&uid, &user_id)?;
                    let rec = self.roster.get_mut(&user_id).expect("checked");
                    rec.overrides.merge(&overrides);
                    let mut fx = self.member_changed(&user_id);
                    fx.extend(self.enforce_call_perms());
                    Ok(fx)
                })
            }
            ClientCmd::MemberRole { user_id, role } => self.set_role(&uid, &user_id, role),
            ClientCmd::RoomTransfer { user_id } => {
                self.check_transfer(&uid, &user_id).and_then(|()| {
                    if self.policy.production {
                        // The new owner's plan is checked off the actor first.
                        Ok(vec![Effect::CheckTransfer {
                            conn,
                            id: id.clone(),
                            target: user_id,
                        }])
                    } else {
                        self.transfer(&uid, &user_id)
                    }
                })
            }
            ClientCmd::RoomUpdate { name, settings } => self.room_update(&uid, name, settings),
            ClientCmd::RtcJoin { audio, video } => self.rtc_join(now, conn, &uid, audio, video),
            ClientCmd::RtcLeave => Ok(self.rtc_leave(conn, &uid)),
            ClientCmd::RtcState { audio, video } => Ok(self.rtc_state(conn, &uid, audio, video)),
            ClientCmd::RtcSignal { to, data } => self.rtc_signal(conn, &uid, &to, data),
            ClientCmd::React { emoji } => self.react(&uid, &emoji),
        };
        match res {
            Ok(fx) => fx,
            Err(e) => vec![Self::error(conn, id, e)],
        }
    }

    // ------------------------------------------------------------------ playback

    fn playback_cmd(&mut self, now: i64, uid: &str, cmd: PlaybackCmd, seq: u64) -> CmdResult {
        let value = match cmd {
            PlaybackCmd::Play(v) | PlaybackCmd::Pause(v) | PlaybackCmd::Seek(v) => v,
            PlaybackCmd::Rate(v) => v,
        };
        if !value.is_finite() {
            return Err(CmdError::bad_request("Invalid number."));
        }
        if let PlaybackCmd::Rate(r) = cmd
            && !(MIN_RATE..=MAX_RATE).contains(&r)
        {
            return Err(CmdError::bad_request("Playback speed must be 0.25–3."));
        }
        if !self.perms_of(uid).control {
            return Err(CmdError::forbidden(
                "You are not allowed to control the player.",
            ));
        }
        if self.playback.media.is_none() || self.is_stale(uid, seq) {
            return Ok(Vec::new());
        }
        let expected = self.clamp_position(self.expected(now));
        let p = &self.playback;
        let cause = match cmd {
            PlaybackCmd::Play(pos) => {
                let pos = self.clamp_position(pos);
                if p.playing && (pos - expected).abs() <= PLAY_DEDUPE_S {
                    return Ok(Vec::new());
                }
                self.playback.playing = true;
                self.playback.position = pos;
                self.playback.at = now;
                PlaybackCause::Play
            }
            PlaybackCmd::Pause(pos) => {
                let pos = self.clamp_position(pos);
                if !p.playing && (pos - p.position).abs() <= PAUSE_DEDUPE_S {
                    return Ok(Vec::new());
                }
                self.playback.playing = false;
                self.playback.position = pos;
                self.playback.at = now;
                PlaybackCause::Pause
            }
            PlaybackCmd::Seek(pos) => {
                let pos = self.clamp_position(pos);
                if (pos - expected).abs() <= SEEK_DEDUPE_S {
                    return Ok(Vec::new());
                }
                self.playback.position = pos;
                self.playback.at = now;
                PlaybackCause::Seek
            }
            PlaybackCmd::Rate(rate) => {
                if rate == p.rate {
                    return Ok(Vec::new());
                }
                self.playback.position = expected;
                self.playback.at = now;
                self.playback.rate = rate;
                PlaybackCause::Rate
            }
        };
        // Any user action on finished media revives it (e.g. seeking back and playing).
        self.finished = false;
        self.bump_seq(SeqOrigin::User(uid.to_owned()));
        Ok(vec![self.playback_msg(Some(uid), cause)])
    }

    /// The single place `playback.seq` is bumped, so every bump is remembered.
    fn bump_seq(&mut self, origin: SeqOrigin) {
        self.playback.seq += 1;
        if self.seq_history.len() == SEQ_HISTORY {
            self.seq_history.pop_front();
        }
        self.seq_history.push_back((self.playback.seq, origin));
    }

    /// A command carrying `seq` (the last one its sender saw) is stale if, since then,
    /// the playback was changed by anyone but that user's own playback commands — or if
    /// the changes since then are no longer all remembered. `meta` bumps are neutral and a
    /// `seq` ahead of the server's counts as current.
    fn is_stale(&self, uid: &str, seq: u64) -> bool {
        let Some(missed) = self.playback.seq.checked_sub(seq).filter(|&n| n > 0) else {
            return false;
        };
        let Ok(missed) = usize::try_from(missed) else {
            return true;
        };
        if missed > self.seq_history.len() {
            return true;
        }
        self.seq_history
            .iter()
            .rev()
            .take(missed)
            .any(|(_, origin)| match origin {
                SeqOrigin::User(u) => u != uid,
                SeqOrigin::Barrier => true,
                SeqOrigin::Neutral => false,
            })
    }

    fn set_status(&mut self, uid: &str, status: MemberStatus) -> Vec<Effect> {
        match self.online.get_mut(uid) {
            Some(p) if p.status != status => {
                p.status = status;
                vec![Effect::Send(
                    Target::All,
                    ServerMsg::Status {
                        user_id: uid.to_owned(),
                        status,
                    },
                )]
            }
            _ => Vec::new(),
        }
    }

    fn report_ended(&mut self, now: i64, media_id: &str) -> Vec<Effect> {
        let Some(media) = &self.playback.media else {
            return Vec::new();
        };
        if media.id != media_id || self.finished {
            return Vec::new();
        }
        if let Some(d) = media.duration
            && self.expected(now) < d - ENDED_TOLERANCE_S
        {
            return Vec::new();
        }
        self.finish_media(now)
    }

    /// The current media is over: advance if allowed, otherwise park at the end.
    fn finish_media(&mut self, now: i64) -> Vec<Effect> {
        if self.settings.autoplay_next && !self.queue.is_empty() {
            let next = self.queue.remove(0);
            self.start_media(now, next);
            return vec![
                self.playback_msg(None, PlaybackCause::Ended),
                self.queue_msg(),
                self.persist_queue(),
            ];
        }
        let end = match self.duration() {
            Some(d) => d,
            None => self.clamp_position(self.expected(now)),
        };
        self.playback.playing = false;
        self.playback.position = end;
        self.playback.at = now;
        self.bump_seq(SeqOrigin::Barrier);
        self.finished = true;
        vec![self.playback_msg(None, PlaybackCause::Ended)]
    }

    /// `meta`: fills in what the player learned. A duration is taken only while unknown; a
    /// title only for YouTube media still carrying the placeholder (oEmbed failed) and only
    /// from someone who may control playback or edit the queue. Both are first-report-wins
    /// and silently ignored otherwise, so stale clients are harmless.
    fn report_meta(
        &mut self,
        uid: &str,
        media_id: &str,
        duration: Option<f64>,
        title: Option<&str>,
    ) -> CmdResult {
        if duration.is_none() && title.is_none() {
            return Err(CmdError::bad_request("Nothing to report."));
        }
        if let Some(d) = duration
            && (!d.is_finite() || d <= 0.0 || d > 1.0e7)
        {
            return Err(CmdError::bad_request("Invalid duration."));
        }
        let perms = self.perms_of(uid);
        let title = title.filter(|_| perms.control || perms.queue);
        let Some(media) = self.playback.media.as_mut() else {
            return Ok(Vec::new());
        };
        if media.id != media_id {
            return Ok(Vec::new());
        }
        let mut changed = false;
        if let Some(d) = duration
            && media.duration.is_none()
        {
            media.duration = Some(d);
            changed = true;
        }
        if media.source == MediaSource::Youtube
            && media.title == YOUTUBE_PLACEHOLDER_TITLE
            && let Some(t) = title.and_then(clean_title)
        {
            media.title = t;
            changed = true;
        }
        if !changed {
            return Ok(Vec::new());
        }
        self.bump_seq(SeqOrigin::Neutral);
        Ok(vec![self.playback_msg(None, PlaybackCause::Media)])
    }

    /// Makes `media` current: playing from 0 after the start lead-in.
    fn start_media(&mut self, now: i64, media: Media) {
        self.playback = Playback {
            media: Some(media),
            playing: true,
            position: 0.0,
            rate: 1.0,
            at: now + START_LEAD_MS,
            seq: self.playback.seq,
        };
        self.bump_seq(SeqOrigin::Barrier);
        self.finished = false;
    }

    /// Nothing is playing (or the last item finished and nothing is queued).
    fn is_idle(&self) -> bool {
        self.playback.media.is_none() || (self.finished && self.queue.is_empty())
    }

    // ------------------------------------------------------------------ queue

    fn require_queue(&self, uid: &str) -> Result<(), CmdError> {
        if self.policy.demo {
            return Err(CmdError::forbidden(
                "The demo room plays one film; the queue is locked.",
            ));
        }
        if self.perms_of(uid).queue {
            Ok(())
        } else {
            Err(CmdError::forbidden(
                "You are not allowed to change the queue.",
            ))
        }
    }

    fn queue_add(
        &mut self,
        conn: ConnId,
        uid: &str,
        id: Option<Number>,
        url: Option<String>,
        file_id: Option<String>,
        mode: QueueMode,
    ) -> CmdResult {
        let request = match (url, file_id) {
            (Some(u), None) if !u.trim().is_empty() => MediaRequest::Url(u.trim().to_owned()),
            (None, Some(f)) if !f.is_empty() => MediaRequest::File(f),
            _ => {
                return Err(CmdError::bad_request(
                    "Provide exactly one of url or fileId.",
                ));
            }
        };
        self.require_queue(uid)?;
        self.check_capacity(mode)?;
        let user = self.roster.get(uid).expect("joined user").user.to_ref();
        Ok(vec![Effect::Resolve {
            conn,
            user,
            id,
            request,
            mode,
        }])
    }

    fn check_capacity(&self, mode: QueueMode) -> Result<(), CmdError> {
        if mode != QueueMode::Now && !self.is_idle() && self.queue.len() >= QUEUE_CAP {
            Err(CmdError::bad_request("The queue is full."))
        } else {
            Ok(())
        }
    }

    /// Second half of `queue.add`, once the media has been resolved.
    pub fn queue_resolved(
        &mut self,
        now: i64,
        conn: ConnId,
        id: Option<Number>,
        mode: QueueMode,
        result: Result<Media, CmdError>,
    ) -> Vec<Effect> {
        let Some(uid) = self.conns.get(&conn).cloned() else {
            return Vec::new();
        };
        let res = result.and_then(|media| {
            // Permissions may have changed while resolving.
            self.require_queue(&uid)?;
            self.check_capacity(mode)?;
            let name = self.name_of(&uid);
            let title = media.title.clone();
            let mut fx = Vec::new();
            if mode == QueueMode::Now || self.is_idle() {
                self.start_media(now, media);
                fx.push(self.playback_msg(Some(&uid), PlaybackCause::Media));
                fx.push(self.system_line(now, format!("{name} started {title}")));
            } else {
                match mode {
                    QueueMode::Next => self.queue.insert(0, media),
                    _ => self.queue.push(media),
                }
                fx.push(self.queue_msg());
                fx.push(self.persist_queue());
                fx.push(self.system_line(now, format!("{name} queued {title}")));
            }
            Ok(fx)
        });
        match res {
            Ok(fx) => fx,
            Err(e) => vec![Self::error(conn, id, e)],
        }
    }

    fn queue_index(&self, item_id: &str) -> Result<usize, CmdError> {
        self.queue
            .iter()
            .position(|m| m.id == item_id)
            .ok_or_else(|| CmdError::not_found("That item is no longer in the queue."))
    }

    fn queue_remove(&mut self, uid: &str, item_id: &str) -> CmdResult {
        self.require_queue(uid)?;
        let i = self.queue_index(item_id)?;
        self.queue.remove(i);
        Ok(vec![self.queue_msg(), self.persist_queue()])
    }

    fn queue_move(&mut self, uid: &str, item_id: &str, to_index: usize) -> CmdResult {
        self.require_queue(uid)?;
        let i = self.queue_index(item_id)?;
        let item = self.queue.remove(i);
        let to = to_index.min(self.queue.len());
        self.queue.insert(to, item);
        if i == to {
            return Ok(Vec::new());
        }
        Ok(vec![self.queue_msg(), self.persist_queue()])
    }

    fn queue_play(&mut self, now: i64, uid: &str, item_id: &str) -> CmdResult {
        self.require_queue(uid)?;
        let i = self.queue_index(item_id)?;
        let media = self.queue.remove(i);
        let line = format!("{} started {}", self.name_of(uid), media.title);
        self.start_media(now, media);
        Ok(vec![
            self.playback_msg(Some(uid), PlaybackCause::Media),
            self.queue_msg(),
            self.persist_queue(),
            self.system_line(now, line),
        ])
    }

    fn queue_next(&mut self, now: i64, uid: &str) -> CmdResult {
        self.require_queue(uid)?;
        let skipped = self.playback.media.as_ref().map(|m| m.title.clone());
        let mut fx = Vec::new();
        if !self.queue.is_empty() {
            let next = self.queue.remove(0);
            self.start_media(now, next);
            fx.push(self.playback_msg(Some(uid), PlaybackCause::Media));
            fx.push(self.queue_msg());
            fx.push(self.persist_queue());
        } else if self.playback.media.is_some() {
            self.unload(now);
            fx.push(self.playback_msg(Some(uid), PlaybackCause::Stop));
        } else {
            return Ok(fx);
        }
        if let Some(title) = skipped {
            let line = format!("{} skipped {title}", self.name_of(uid));
            fx.push(self.system_line(now, line));
        }
        Ok(fx)
    }

    fn queue_clear(&mut self, now: i64, uid: &str) -> CmdResult {
        self.require_queue(uid)?;
        if self.queue.is_empty() {
            return Ok(Vec::new());
        }
        self.queue.clear();
        let line = format!("{} cleared the queue", self.name_of(uid));
        Ok(vec![
            self.queue_msg(),
            self.persist_queue(),
            self.system_line(now, line),
        ])
    }

    fn stop(&mut self, now: i64, uid: &str) -> CmdResult {
        self.require_queue(uid)?;
        let Some(title) = self.playback.media.as_ref().map(|m| m.title.clone()) else {
            return Ok(Vec::new());
        };
        self.unload(now);
        let line = format!("{} stopped {title}", self.name_of(uid));
        Ok(vec![
            self.playback_msg(Some(uid), PlaybackCause::Stop),
            self.system_line(now, line),
        ])
    }

    fn unload(&mut self, now: i64) {
        self.playback = Playback {
            seq: self.playback.seq,
            ..Playback::idle(now)
        };
        self.bump_seq(SeqOrigin::Barrier);
        self.finished = false;
    }

    // ------------------------------------------------------------------ chat

    fn chat(&mut self, now: i64, uid: &str, text: &str) -> CmdResult {
        if !self.perms_of(uid).chat {
            return Err(CmdError::forbidden("You are not allowed to chat here."));
        }
        let text = text.trim();
        let len = text.chars().count();
        if len == 0 || len > CHAT_MAX_CHARS {
            return Err(CmdError::bad_request("Messages must be 1–2000 characters."));
        }
        let user = self.roster.get(uid).map(|m| m.user.to_ref());
        let msg = ChatMessage {
            id: self.next_chat_id(),
            kind: ChatKind::User,
            user,
            text: text.to_owned(),
            at: now,
        };
        Ok(vec![self.push_chat(msg)])
    }

    // ------------------------------------------------------------------ moderation

    fn require_privileged(&self, uid: &str) -> Result<(), CmdError> {
        if self.is_privileged(uid) {
            Ok(())
        } else {
            Err(CmdError::forbidden(
                "Only the owner and moderators can do that.",
            ))
        }
    }

    fn require_owner_like(&self, uid: &str) -> Result<(), CmdError> {
        if self.is_owner_like(uid) {
            Ok(())
        } else {
            Err(CmdError::forbidden("Only the room owner can do that."))
        }
    }

    /// Target rules: nobody acts on themselves or the owner; admins only by admins;
    /// moderators only by the owner or an admin.
    fn check_target(&self, actor: &str, target: &str) -> Result<(), CmdError> {
        if actor == target {
            return Err(CmdError::bad_request("You cannot do that to yourself."));
        }
        if !self.roster.contains_key(target) {
            return Err(CmdError::not_found(
                "That user is not a member of this room.",
            ));
        }
        if self.role_of(target) == RoomRole::Owner {
            return Err(CmdError::forbidden("Nobody can do that to the room owner."));
        }
        if self.is_admin(target) && !self.is_admin(actor) {
            return Err(CmdError::forbidden(
                "Only an admin can do that to an admin.",
            ));
        }
        if self.role_of(target) == RoomRole::Moderator && !self.is_owner_like(actor) {
            return Err(CmdError::forbidden(
                "Only the owner can do that to a moderator.",
            ));
        }
        Ok(())
    }

    fn kick(&mut self, now: i64, actor: &str, target: &str, ban: bool) -> CmdResult {
        self.require_privileged(actor)?;
        self.check_target(actor, target)?;
        let name = self.name_of(target);
        let guest = self.is_guest(target);
        let conns = self.drop_user(target);
        let mut fx = Vec::new();
        if !conns.is_empty() {
            fx.push(Effect::Kick {
                conns,
                reason: if ban {
                    KickReason::Ban
                } else {
                    KickReason::Kick
                },
            });
        }
        fx.extend(self.end_call(target, None));
        if guest {
            // Kicked or banned, a guest is deleted (PRODUCTION §3.3); there is nobody to keep a
            // ban for. The room forgets them too.
            self.roster.remove(target);
            self.call_join_times.remove(target);
            fx.push(Effect::Persist(PersistOp::DeleteGuest(target.to_owned())));
            let verb = if ban { "banned" } else { "kicked" };
            fx.push(self.system_line(now, format!("{name} was {verb}")));
        } else if ban {
            self.roster.get_mut(target).expect("checked").banned = true;
            fx.extend(self.persist_member(target));
            fx.push(self.bans_msg());
            fx.push(self.system_line(now, format!("{name} was banned")));
        } else if !fx.is_empty() {
            fx.push(self.system_line(now, format!("{name} was kicked")));
        } else {
            return Ok(Vec::new());
        }
        fx.push(self.members_msg());
        Ok(fx)
    }

    fn unban(&mut self, actor: &str, target: &str) -> CmdResult {
        self.require_privileged(actor)?;
        self.check_target(actor, target)?;
        let rec = self.roster.get_mut(target).expect("checked");
        if !rec.banned {
            return Ok(Vec::new());
        }
        rec.banned = false;
        let mut fx: Vec<Effect> = self.persist_member(target).into_iter().collect();
        fx.push(self.bans_msg());
        Ok(fx)
    }

    /// After a member's role or overrides changed: persist, `members` to all, `self` to them.
    fn member_changed(&self, target: &str) -> Vec<Effect> {
        let mut fx: Vec<Effect> = self.persist_member(target).into_iter().collect();
        if self.online.contains_key(target) {
            fx.push(self.members_msg());
        }
        fx.extend(self.self_msg(target));
        fx
    }

    fn set_role(&mut self, actor: &str, target: &str, role: AssignableRole) -> CmdResult {
        self.require_owner_like(actor)?;
        self.check_target(actor, target)?;
        if role == AssignableRole::Moderator && self.is_guest(target) {
            return Err(CmdError::forbidden("Guests cannot be moderators."));
        }
        let was_privileged = self.is_privileged(target);
        let rec = self.roster.get_mut(target).expect("checked");
        rec.role = match role {
            AssignableRole::Moderator => StoredRole::Moderator,
            AssignableRole::Member => StoredRole::Member,
        };
        let mut fx = self.member_changed(target);
        // Bans are only visible to privileged users; keep the target's view consistent.
        if was_privileged != self.is_privileged(target) {
            let conns = self.conns_of(target);
            if !conns.is_empty() {
                let bans = if self.is_privileged(target) {
                    self.bans()
                } else {
                    Vec::new()
                };
                fx.push(Effect::Send(Target::Conns(conns), ServerMsg::Bans { bans }));
            }
        }
        fx.extend(self.enforce_call_perms());
        Ok(fx)
    }

    /// Everything `room.transfer` needs that the room itself can tell.
    fn check_transfer(&self, actor: &str, target: &str) -> Result<(), CmdError> {
        self.require_owner_like(actor)?;
        if self.policy.demo {
            return Err(CmdError::forbidden("A demo room cannot be given away."));
        }
        if target == self.owner_id {
            return Err(CmdError::bad_request("They already own this room."));
        }
        let rec = self
            .roster
            .get(target)
            .ok_or_else(|| CmdError::not_found("That user is not a member of this room."))?;
        if rec.banned {
            return Err(CmdError::bad_request("Unban them first."));
        }
        if rec.user.guest {
            return Err(CmdError::forbidden("A guest cannot own a room."));
        }
        Ok(())
    }

    /// Second half of a production-mode `room.transfer`: `result` says whether the new owner's
    /// plan has room for one more room. Everything else is checked again (things may have
    /// changed meanwhile).
    pub fn transfer_checked(
        &mut self,
        conn: ConnId,
        id: Option<Number>,
        target: &str,
        result: Result<(), CmdError>,
    ) -> Vec<Effect> {
        let Some(uid) = self.conns.get(&conn).cloned() else {
            return Vec::new();
        };
        let res = result
            .and_then(|()| self.check_transfer(&uid, target))
            .and_then(|()| self.transfer(&uid, target));
        match res {
            Ok(fx) => fx,
            Err(e) => vec![Self::error(conn, id, e)],
        }
    }

    /// Hands the room to `target` (already checked by [`Self::check_transfer`]).
    fn transfer(&mut self, actor: &str, target: &str) -> CmdResult {
        self.check_transfer(actor, target)?;
        let previous = std::mem::replace(&mut self.owner_id, target.to_owned());
        if let Some(prev) = self.roster.get_mut(&previous) {
            prev.role = StoredRole::Moderator;
        }
        // The owner's own row keeps the plain role; ownership lives in `rooms.owner_id`.
        self.roster.get_mut(target).expect("checked").role = StoredRole::Member;

        let mut fx = vec![self.persist_room()];
        fx.extend(self.persist_member(&previous));
        fx.extend(self.persist_member(target));
        fx.push(Effect::Send(
            Target::All,
            ServerMsg::Room {
                room: self.room_brief(),
            },
        ));
        fx.push(self.members_msg());
        fx.extend(self.self_msg(&previous));
        fx.extend(self.self_msg(target));
        Ok(fx)
    }

    fn room_update(
        &mut self,
        actor: &str,
        name: Option<String>,
        settings: Option<RoomSettingsPatch>,
    ) -> CmdResult {
        self.require_owner_like(actor)?;
        let name = match name {
            Some(n) => Some(validate_room_name(&n).map_err(CmdError::bad_request)?),
            None => None,
        };
        if self.policy.demo && name.is_some() {
            return Err(CmdError::forbidden("The demo room cannot be renamed."));
        }
        // Public links are switched on and off through REST (`PATCH /rooms/:id`), where the
        // plan is checked and the room's guests are removed.
        if settings.is_some_and(|s| {
            s.guest_access
                .is_some_and(|g| g != self.settings.guest_access)
        }) {
            return Err(CmdError::forbidden(
                "The public link is switched in the room's share settings.",
            ));
        }
        let mut fx = self.update_room(name, settings);
        fx.insert(0, self.persist_room());
        Ok(fx)
    }

    // ------------------------------------------------------------------ call

    /// Ends `user_id`'s call session, if any: `rtc.left {reason}` to its connection when
    /// it did not ask to leave, then `rtc.peer.gone` to the room.
    fn end_call(&mut self, user_id: &str, reason: Option<RtcLeftReason>) -> Vec<Effect> {
        let Some(s) = self.call.remove(user_id) else {
            return Vec::new();
        };
        let mut fx = Vec::new();
        if let Some(reason) = reason {
            fx.push(Effect::Send(
                Target::Conns(vec![s.conn]),
                ServerMsg::RtcLeft { reason },
            ));
        }
        fx.push(Effect::Send(
            Target::All,
            ServerMsg::RtcPeerGone { peer_id: s.peer_id },
        ));
        fx
    }

    /// The connection went away: end the session it carried.
    fn end_call_on_conn(&mut self, conn: ConnId) -> Vec<Effect> {
        let user = self
            .call
            .iter()
            .find(|(_, s)| s.conn == conn)
            .map(|(u, _)| u.clone());
        match user {
            Some(u) => self.end_call(&u, None),
            None => Vec::new(),
        }
    }

    /// After a permission change: participants who lost `call` are removed.
    fn enforce_call_perms(&mut self) -> Vec<Effect> {
        let mut lost: Vec<String> = self
            .call
            .keys()
            .filter(|u| !self.perms_of(u).call)
            .cloned()
            .collect();
        lost.sort();
        lost.iter()
            .flat_map(|u| self.end_call(u, Some(RtcLeftReason::Forbidden)))
            .collect()
    }

    fn rtc_join(
        &mut self,
        now: i64,
        conn: ConnId,
        uid: &str,
        audio: bool,
        video: bool,
    ) -> CmdResult {
        if !self.perms_of(uid).call {
            return Err(CmdError::forbidden(
                "You are not allowed to join the call here.",
            ));
        }
        // Every join is fanned out to the whole room: a user cycling sessions (from any
        // number of connections) is cut off. The existing session is left as it is.
        let since = now - CALL_REJOIN_WINDOW_MS;
        self.call_join_times.retain(|_, times| {
            while times.front().is_some_and(|&t| t <= since) {
                times.pop_front();
            }
            !times.is_empty()
        });
        if self
            .call_join_times
            .get(uid)
            .is_some_and(|times| times.len() >= CALL_REJOIN_MAX)
        {
            return Err(CmdError::new(
                ErrorCode::RateLimited,
                "You are joining the call too often. Wait a few seconds.",
            ));
        }
        let mut fx = Vec::new();
        match self.call.get(uid) {
            // Another tab or device takes the session over. Joining again from the same
            // connection restarts it (new peer id) without telling it it moved.
            Some(old) => {
                let reason = (old.conn != conn).then_some(RtcLeftReason::Moved);
                fx.extend(self.end_call(uid, reason));
            }
            None if self.call.len() >= self.call_max => {
                return Ok(vec![Effect::Send(
                    Target::Conns(vec![conn]),
                    ServerMsg::RtcLeft {
                        reason: RtcLeftReason::Full,
                    },
                )]);
            }
            None => {}
        }
        let peers = self.call_peers();
        self.call_join_times
            .entry(uid.to_owned())
            .or_default()
            .push_back(now);
        self.call_joins += 1;
        let session = CallSession {
            peer_id: (self.new_peer_id)(),
            conn,
            audio,
            video,
            since: self.call_joins,
        };
        let peer = self.rtc_peer(uid, &session);
        self.call.insert(uid.to_owned(), session);
        fx.push(Effect::CallJoined {
            conn,
            user_id: uid.to_owned(),
            peer_id: peer.peer_id.clone(),
            peers,
        });
        fx.push(Effect::Send(Target::All, ServerMsg::RtcPeer { peer }));
        Ok(fx)
    }

    /// The session of `uid` if `conn` carries it.
    fn session_on(&self, conn: ConnId, uid: &str) -> Option<&CallSession> {
        self.call.get(uid).filter(|s| s.conn == conn)
    }

    fn rtc_leave(&mut self, conn: ConnId, uid: &str) -> Vec<Effect> {
        if self.session_on(conn, uid).is_none() {
            return Vec::new();
        }
        self.end_call(uid, None)
    }

    fn rtc_state(&mut self, conn: ConnId, uid: &str, audio: bool, video: bool) -> Vec<Effect> {
        if self.session_on(conn, uid).is_none() {
            return Vec::new();
        }
        let s = self.call.get_mut(uid).expect("checked");
        if (s.audio, s.video) == (audio, video) {
            return Vec::new();
        }
        s.audio = audio;
        s.video = video;
        let peer = self.rtc_peer(uid, &self.call[uid]);
        vec![Effect::Send(Target::All, ServerMsg::RtcPeer { peer })]
    }

    fn rtc_signal(&self, conn: ConnId, uid: &str, to: &str, data: SignalData) -> CmdResult {
        if data.len() > MAX_SIGNAL_BYTES {
            return Err(CmdError::bad_request(
                "Signalling data is too large (32 KB at most).",
            ));
        }
        let Some(from) = self.session_on(conn, uid) else {
            return Ok(Vec::new());
        };
        let target = self
            .call
            .values()
            .find(|s| s.peer_id == to && s.peer_id != from.peer_id);
        Ok(match target {
            Some(t) => vec![Effect::Send(
                Target::Conns(vec![t.conn]),
                ServerMsg::RtcSignal {
                    from: from.peer_id.clone(),
                    data,
                },
            )],
            None => Vec::new(),
        })
    }

    // ------------------------------------------------------------------ reactions

    fn react(&self, uid: &str, emoji: &str) -> CmdResult {
        if !self.perms_of(uid).chat {
            return Err(CmdError::forbidden("You are not allowed to react here."));
        }
        let emoji = canonical_reaction(emoji)
            .ok_or_else(|| CmdError::bad_request("That reaction is not available."))?;
        Ok(vec![Effect::Send(
            Target::All,
            ServerMsg::Reaction {
                user_id: uid.to_owned(),
                emoji: emoji.to_owned(),
            },
        )])
    }
}

/// Trims and validates a room name (1–60 characters).
pub fn validate_room_name(name: &str) -> Result<String, &'static str> {
    let n = name.trim();
    let len = n.chars().count();
    if len == 0 || len > ROOM_NAME_MAX_CHARS || n.chars().any(char::is_control) {
        Err("Room names must be 1–60 characters.")
    } else {
        Ok(n.to_owned())
    }
}

/// Invisible format characters a title must not carry: soft hyphen, bidi marks, embeddings,
/// overrides and isolates, zero-width characters, word joiner and invisible operators,
/// byte-order mark and interlinear annotation controls.
fn is_invisible_format(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{061C}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}'
    )
}

/// Cleans a player-reported media title: invisible format characters (see
/// [`is_invisible_format`]) are dropped, every run of whitespace or control characters
/// (newlines included) becomes one space, the ends are trimmed, and at most
/// [`MEDIA_TITLE_MAX_CHARS`] characters are kept. `None` if nothing is left.
fn clean_title(raw: &str) -> Option<String> {
    let mut out = String::new();
    let mut len = 0;
    let mut gap = false;
    for c in raw.chars().filter(|&c| !is_invisible_format(c)) {
        if c.is_whitespace() || c.is_control() {
            gap = len > 0;
            continue;
        }
        let need = 1 + usize::from(gap);
        if len + need > MEDIA_TITLE_MAX_CHARS {
            break;
        }
        if gap {
            out.push(' ');
            gap = false;
        }
        out.push(c);
        len += need;
    }
    (len > 0).then_some(out)
}

#[derive(Debug, Clone, Copy)]
enum PlaybackCmd {
    Play(f64),
    Pause(f64),
    Seek(f64),
    Rate(f64),
}

#[cfg(test)]
mod tests;
