//! Wire types of the room WebSocket (PROTOCOL.md §1 and §3) plus the shared media and
//! playback types that are also persisted as JSON.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Number;
use serde_json::value::RawValue;

pub use crate::ice::IceServer;

/// `UserRef` — a compact reference to a user (`name` is the display name).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserRef {
    pub id: String,
    pub name: String,
    pub avatar_color: String,
    /// A guest without an account (PRODUCTION §3.3). Absent in JSON persisted before 0.2.
    #[serde(default)]
    pub guest: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaSource {
    Youtube,
    File,
    Direct,
    Hls,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    Video,
    Audio,
}

/// One playable item: the current media or a queue entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Media {
    pub id: String,
    pub source: MediaSource,
    pub kind: MediaKind,
    pub url: String,
    #[serde(rename = "ref")]
    pub ref_: Option<String>,
    pub title: String,
    pub thumbnail: Option<String>,
    pub duration: Option<f64>,
    pub added_by: UserRef,
    pub added_at: i64,
    /// `source: "file"`: the library file's subtitle tracks; otherwise empty. Absent in
    /// snapshots written before subtitles existed.
    #[serde(default)]
    pub subtitles: Vec<Subtitle>,
}

/// `Subtitle` — one WebVTT track of a library file (PROTOCOL §1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Subtitle {
    pub id: String,
    pub file_id: String,
    pub label: String,
    pub language: Option<String>,
    pub origin: String,
    /// `/api/subtitles/{id}.vtt?v=…`
    pub url: String,
    pub created_at: i64,
}

/// Authoritative playback state. `position` is valid at server time `at` (epoch ms).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Playback {
    pub media: Option<Media>,
    pub playing: bool,
    pub position: f64,
    pub rate: f64,
    pub at: i64,
    pub seq: u64,
}

impl Playback {
    pub fn idle(now: i64) -> Self {
        Self {
            media: None,
            playing: false,
            position: 0.0,
            rate: 1.0,
            at: now,
            seq: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomSettings {
    pub listed: bool,
    pub locked: bool,
    pub default_control: bool,
    pub default_queue: bool,
    pub default_chat: bool,
    pub default_call: bool,
    pub autoplay_next: bool,
    /// People without an account may join through the room's public link (PRODUCTION §3.3).
    pub guest_access: bool,
}

impl Default for RoomSettings {
    fn default() -> Self {
        Self {
            listed: false,
            locked: false,
            default_control: true,
            default_queue: true,
            default_chat: true,
            default_call: true,
            autoplay_next: true,
            guest_access: false,
        }
    }
}

/// `Partial<RoomSettings>`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomSettingsPatch {
    pub listed: Option<bool>,
    pub locked: Option<bool>,
    pub default_control: Option<bool>,
    pub default_queue: Option<bool>,
    pub default_chat: Option<bool>,
    pub default_call: Option<bool>,
    pub autoplay_next: Option<bool>,
    pub guest_access: Option<bool>,
}

impl RoomSettings {
    pub fn apply(&mut self, p: &RoomSettingsPatch) {
        let set = |dst: &mut bool, src: Option<bool>| {
            if let Some(v) = src {
                *dst = v;
            }
        };
        set(&mut self.listed, p.listed);
        set(&mut self.locked, p.locked);
        set(&mut self.default_control, p.default_control);
        set(&mut self.default_queue, p.default_queue);
        set(&mut self.default_chat, p.default_chat);
        set(&mut self.default_call, p.default_call);
        set(&mut self.autoplay_next, p.autoplay_next);
        set(&mut self.guest_access, p.guest_access);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RoomRole {
    Owner,
    Moderator,
    Member,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Perms {
    pub control: bool,
    pub queue: bool,
    pub chat: bool,
    /// Microphone and camera: joining the room's call.
    pub call: bool,
}

impl Perms {
    pub const ALL: Perms = Perms {
        control: true,
        queue: true,
        chat: true,
        call: true,
    };
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct PermOverrides {
    pub control: Option<bool>,
    pub queue: Option<bool>,
    pub chat: Option<bool>,
    pub call: Option<bool>,
}

/// `Partial<PermOverrides>`: an absent key leaves the override alone, `null` clears it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct PermOverridesPatch {
    #[serde(default, deserialize_with = "present")]
    pub control: Option<Option<bool>>,
    #[serde(default, deserialize_with = "present")]
    pub queue: Option<Option<bool>>,
    #[serde(default, deserialize_with = "present")]
    pub chat: Option<Option<bool>>,
    #[serde(default, deserialize_with = "present")]
    pub call: Option<Option<bool>>,
}

/// Maps a present key (including `null`) to `Some(..)`, so `None` means "key absent".
pub(crate) fn present<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

impl PermOverrides {
    pub fn merge(&mut self, p: &PermOverridesPatch) {
        if let Some(v) = p.control {
            self.control = v;
        }
        if let Some(v) = p.queue {
            self.queue = v;
        }
        if let Some(v) = p.chat {
            self.chat = v;
        }
        if let Some(v) = p.call {
            self.call = v;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemberStatus {
    Idle,
    Ready,
    Buffering,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub user: UserRef,
    pub role: RoomRole,
    pub is_admin: bool,
    pub perms: Perms,
    pub overrides: PermOverrides,
    pub status: MemberStatus,
    pub connections: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatKind {
    User,
    System,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChatMessage {
    pub id: String,
    pub kind: ChatKind,
    pub user: Option<UserRef>,
    pub text: String,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelfInfo {
    pub user_id: String,
    pub role: RoomRole,
    pub is_admin: bool,
    pub perms: Perms,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomBrief {
    pub id: String,
    pub name: String,
    pub owner_id: String,
    pub settings: RoomSettings,
}

/// `RtcPeer`: one participant of the room's call.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RtcPeer {
    pub peer_id: String,
    pub user: UserRef,
    pub audio: bool,
    pub video: bool,
}

/// `hello.call`: who is in the call right now and how many it holds.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CallInfo {
    pub peers: Vec<RtcPeer>,
    pub max: usize,
}

/// Why a call session ended without its owner asking (`rtc.left`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RtcLeftReason {
    /// The same user joined from another connection.
    Moved,
    /// `perms.call` is missing (never had it, or it was revoked).
    Forbidden,
    /// The call is at `SAMEFRAME_CALL_MAX`.
    Full,
}

/// `rtc.signal.data`: an opaque JSON object relayed verbatim. It is kept as raw JSON
/// text and never inspected beyond its size.
#[derive(Debug, Clone)]
pub struct SignalData(Box<RawValue>);

impl SignalData {
    /// Serialised size in bytes.
    pub fn len(&self) -> usize {
        self.0.get().len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.get().is_empty()
    }

    pub fn as_str(&self) -> &str {
        self.0.get()
    }
}

impl PartialEq for SignalData {
    fn eq(&self, other: &Self) -> bool {
        self.0.get() == other.0.get()
    }
}

impl Serialize for SignalData {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}

impl<'de> Deserialize<'de> for SignalData {
    /// Commands arrive through a `Value` (see [`ClientFrame::parse`]), where a borrowed
    /// `RawValue` is not available: take the value and write it back out compactly.
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = serde_json::Value::deserialize(d)?;
        if !v.is_object() {
            return Err(serde::de::Error::custom("data must be an object"));
        }
        serde_json::value::to_raw_value(&v)
            .map(SignalData)
            .map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaybackCause {
    Play,
    Pause,
    Seek,
    Rate,
    Media,
    Ended,
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KickReason {
    Kick,
    Ban,
    RoomDeleted,
    AccountDisabled,
    SignedOut,
    /// The user opened more connections to the room than allowed; the oldest one goes.
    /// Closed with 4001 so the displaced tab does not reconnect and push out another one.
    TooManyConnections,
    /// The room's public link was switched off or reset; its guests are gone (PRODUCTION §3.3).
    GuestAccessOff,
}

impl KickReason {
    /// WebSocket close code that accompanies a `kicked` message (PROTOCOL §3.3).
    pub fn close_code(self) -> u16 {
        match self {
            KickReason::Kick
            | KickReason::Ban
            | KickReason::RoomDeleted
            | KickReason::TooManyConnections
            | KickReason::GuestAccessOff => CLOSE_KICKED,
            KickReason::AccountDisabled | KickReason::SignedOut => CLOSE_SESSION_ENDED,
        }
    }
}

pub const CLOSE_KICKED: u16 = 4001;
pub const CLOSE_SESSION_ENDED: u16 = 4002;
pub const CLOSE_GOING_AWAY: u16 = 1001;
pub const CLOSE_POLICY: u16 = 1008;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    Forbidden,
    BadRequest,
    RateLimited,
    NotFound,
    Unsupported,
}

/// Server → client messages, discriminated by `t`.
// `hello` is the big one but is sent once per connection; messages are short-lived
// (serialised once and dropped), so boxing it would only add an allocation.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "t")]
pub enum ServerMsg {
    #[serde(rename = "hello")]
    Hello {
        #[serde(rename = "self")]
        self_: SelfInfo,
        room: RoomBrief,
        members: Vec<Member>,
        playback: Playback,
        queue: Vec<Media>,
        chat: Vec<ChatMessage>,
        bans: Vec<UserRef>,
        call: CallInfo,
        now: i64,
    },
    #[serde(rename = "pong")]
    Pong { c: Number, s: i64 },
    #[serde(rename = "playback")]
    Playback {
        playback: Playback,
        by: Option<String>,
        cause: PlaybackCause,
    },
    #[serde(rename = "queue")]
    Queue { queue: Vec<Media> },
    #[serde(rename = "members")]
    Members { members: Vec<Member> },
    #[serde(rename = "status")]
    Status {
        #[serde(rename = "userId")]
        user_id: String,
        status: MemberStatus,
    },
    #[serde(rename = "room")]
    Room { room: RoomBrief },
    #[serde(rename = "bans")]
    Bans { bans: Vec<UserRef> },
    #[serde(rename = "chat")]
    Chat { message: ChatMessage },
    #[serde(rename = "self")]
    SelfChanged {
        #[serde(rename = "self")]
        self_: SelfInfo,
    },
    #[serde(rename = "kicked")]
    Kicked { reason: KickReason },
    /// Answer to `rtc.join`, to the joining connection only.
    #[serde(rename = "rtc.joined")]
    RtcJoined {
        #[serde(rename = "self")]
        self_: String,
        peers: Vec<RtcPeer>,
        #[serde(rename = "iceServers")]
        ice_servers: Vec<IceServer>,
    },
    #[serde(rename = "rtc.peer")]
    RtcPeer { peer: RtcPeer },
    #[serde(rename = "rtc.peer.gone")]
    RtcPeerGone {
        #[serde(rename = "peerId")]
        peer_id: String,
    },
    #[serde(rename = "rtc.signal")]
    RtcSignal { from: String, data: SignalData },
    #[serde(rename = "rtc.left")]
    RtcLeft { reason: RtcLeftReason },
    #[serde(rename = "reaction")]
    Reaction {
        #[serde(rename = "userId")]
        user_id: String,
        emoji: String,
    },
    #[serde(rename = "error")]
    Error {
        code: ErrorCode,
        message: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        re: Option<Number>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueueMode {
    Now,
    Next,
    #[default]
    Last,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReportedStatus {
    Ready,
    Buffering,
    Error,
}

impl From<ReportedStatus> for MemberStatus {
    fn from(s: ReportedStatus) -> Self {
        match s {
            ReportedStatus::Ready => MemberStatus::Ready,
            ReportedStatus::Buffering => MemberStatus::Buffering,
            ReportedStatus::Error => MemberStatus::Error,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AssignableRole {
    Moderator,
    Member,
}

/// Client → server commands, discriminated by `t`. `ping` is answered by the connection
/// task itself and never reaches the room actor.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "t")]
pub enum ClientCmd {
    #[serde(rename = "ping")]
    Ping { c: Number },
    #[serde(rename = "play")]
    Play { position: f64, seq: u64 },
    #[serde(rename = "pause")]
    Pause { position: f64, seq: u64 },
    #[serde(rename = "seek")]
    Seek { position: f64, seq: u64 },
    #[serde(rename = "rate")]
    Rate { rate: f64, seq: u64 },
    #[serde(rename = "status")]
    Status { status: ReportedStatus },
    #[serde(rename = "ended")]
    Ended {
        #[serde(rename = "mediaId")]
        media_id: String,
    },
    #[serde(rename = "meta")]
    /// At least one of `duration` / `title` must be present.
    Meta {
        #[serde(rename = "mediaId")]
        media_id: String,
        duration: Option<f64>,
        title: Option<String>,
    },
    #[serde(rename = "queue.add")]
    QueueAdd {
        url: Option<String>,
        #[serde(rename = "fileId")]
        file_id: Option<String>,
        #[serde(default)]
        mode: QueueMode,
    },
    #[serde(rename = "queue.remove")]
    QueueRemove {
        #[serde(rename = "itemId")]
        item_id: String,
    },
    #[serde(rename = "queue.move")]
    QueueMove {
        #[serde(rename = "itemId")]
        item_id: String,
        #[serde(rename = "toIndex")]
        to_index: usize,
    },
    #[serde(rename = "queue.play")]
    QueuePlay {
        #[serde(rename = "itemId")]
        item_id: String,
    },
    #[serde(rename = "queue.next")]
    QueueNext,
    #[serde(rename = "queue.clear")]
    QueueClear,
    #[serde(rename = "stop")]
    Stop,
    #[serde(rename = "chat")]
    Chat { text: String },
    #[serde(rename = "member.kick")]
    MemberKick {
        #[serde(rename = "userId")]
        user_id: String,
    },
    #[serde(rename = "member.ban")]
    MemberBan {
        #[serde(rename = "userId")]
        user_id: String,
    },
    #[serde(rename = "member.unban")]
    MemberUnban {
        #[serde(rename = "userId")]
        user_id: String,
    },
    #[serde(rename = "member.perms")]
    MemberPerms {
        #[serde(rename = "userId")]
        user_id: String,
        overrides: PermOverridesPatch,
    },
    #[serde(rename = "member.role")]
    MemberRole {
        #[serde(rename = "userId")]
        user_id: String,
        role: AssignableRole,
    },
    #[serde(rename = "room.transfer")]
    RoomTransfer {
        #[serde(rename = "userId")]
        user_id: String,
    },
    #[serde(rename = "room.update")]
    RoomUpdate {
        name: Option<String>,
        settings: Option<RoomSettingsPatch>,
    },
    #[serde(rename = "rtc.join")]
    RtcJoin { audio: bool, video: bool },
    #[serde(rename = "rtc.leave")]
    RtcLeave,
    #[serde(rename = "rtc.state")]
    RtcState { audio: bool, video: bool },
    #[serde(rename = "rtc.signal")]
    RtcSignal { to: String, data: SignalData },
    #[serde(rename = "react")]
    React { emoji: String },
}

/// A parsed client frame: the command plus its optional correlation `id`.
#[derive(Debug, Clone, PartialEq)]
pub struct ClientFrame {
    pub id: Option<Number>,
    pub cmd: ClientCmd,
}

/// Why a frame could not be parsed; carries the `id` when it was readable.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameError {
    pub id: Option<Number>,
    pub message: String,
}

impl ClientFrame {
    /// Parses one text frame. The `id` is extracted separately so that it can be echoed
    /// even when the command itself is malformed.
    pub fn parse(text: &str) -> Result<Self, FrameError> {
        let value: serde_json::Value = serde_json::from_str(text).map_err(|_| FrameError {
            id: None,
            message: "Malformed JSON.".into(),
        })?;
        let id = match value.get("id") {
            Some(serde_json::Value::Number(n)) => Some(n.clone()),
            _ => None,
        };
        match ClientCmd::deserialize(value) {
            Ok(cmd) => Ok(Self { id, cmd }),
            Err(e) => Err(FrameError {
                id,
                message: format!("Invalid command: {e}"),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_commands_and_ids() {
        let f = ClientFrame::parse(r#"{"t":"play","position":1.5,"seq":3,"id":7}"#).unwrap();
        assert_eq!(f.id, Some(Number::from(7)));
        assert_eq!(
            f.cmd,
            ClientCmd::Play {
                position: 1.5,
                seq: 3
            }
        );
        let f = ClientFrame::parse(r#"{"t":"queue.add","url":"https://x/y.mp4"}"#).unwrap();
        assert_eq!(
            f.cmd,
            ClientCmd::QueueAdd {
                url: Some("https://x/y.mp4".into()),
                file_id: None,
                mode: QueueMode::Last
            }
        );
        let f = ClientFrame::parse(r#"{"t":"queue.next"}"#).unwrap();
        assert_eq!(f.cmd, ClientCmd::QueueNext);
    }

    #[test]
    fn bad_frames_keep_id() {
        let e = ClientFrame::parse(r#"{"t":"nope","id":4}"#).unwrap_err();
        assert_eq!(e.id, Some(Number::from(4)));
        let e = ClientFrame::parse("not json").unwrap_err();
        assert_eq!(e.id, None);
    }

    #[test]
    fn perm_patch_distinguishes_absent_and_null() {
        let f = ClientFrame::parse(
            r#"{"t":"member.perms","userId":"u","overrides":{"control":null,"chat":false}}"#,
        )
        .unwrap();
        let ClientCmd::MemberPerms { overrides, .. } = f.cmd else {
            panic!()
        };
        assert_eq!(overrides.control, Some(None));
        assert_eq!(overrides.queue, None);
        assert_eq!(overrides.chat, Some(Some(false)));
    }

    #[test]
    fn server_messages_serialize_with_tag() {
        let s = serde_json::to_string(&ServerMsg::Kicked {
            reason: KickReason::RoomDeleted,
        })
        .unwrap();
        assert_eq!(s, r#"{"t":"kicked","reason":"room_deleted"}"#);
        let s = serde_json::to_string(&ServerMsg::Error {
            code: ErrorCode::RateLimited,
            message: "x".into(),
            re: None,
        })
        .unwrap();
        assert_eq!(s, r#"{"t":"error","code":"rate_limited","message":"x"}"#);
        let s = serde_json::to_string(&ServerMsg::RtcLeft {
            reason: RtcLeftReason::Moved,
        })
        .unwrap();
        assert_eq!(s, r#"{"t":"rtc.left","reason":"moved"}"#);
        let s = serde_json::to_string(&ServerMsg::RtcPeerGone {
            peer_id: "p1".into(),
        })
        .unwrap();
        assert_eq!(s, r#"{"t":"rtc.peer.gone","peerId":"p1"}"#);
    }

    /// The payload goes through a `Value`, so it comes out compact and with object keys in
    /// sorted order; strings (the SDP) are untouched.
    #[test]
    fn signal_data_is_relayed_verbatim() {
        let f = ClientFrame::parse(
            r#"{"t":"rtc.signal","to":"p2","data":{"description":{"sdp":"v=0\r\no=- 1 2 IN IP4 127.0.0.1\r\n","type":"offer"}}}"#,
        )
        .unwrap();
        let ClientCmd::RtcSignal { to, data } = f.cmd else {
            panic!()
        };
        assert_eq!(to, "p2");
        let out = serde_json::to_string(&ServerMsg::RtcSignal {
            from: "p1".into(),
            data,
        })
        .unwrap();
        assert_eq!(
            out,
            r#"{"t":"rtc.signal","from":"p1","data":{"description":{"sdp":"v=0\r\no=- 1 2 IN IP4 127.0.0.1\r\n","type":"offer"}}}"#
        );
        for bad in [
            r#"{"t":"rtc.signal","to":"p2","data":"x"}"#,
            r#"{"t":"rtc.signal","to":"p2","data":[1]}"#,
            r#"{"t":"rtc.signal","to":"p2"}"#,
        ] {
            assert!(ClientFrame::parse(bad).is_err(), "{bad}");
        }
        let f =
            ClientFrame::parse(r#"{"t":"member.perms","userId":"u","overrides":{"call":false}}"#)
                .unwrap();
        let ClientCmd::MemberPerms { overrides, .. } = f.cmd else {
            panic!()
        };
        assert_eq!(overrides.call, Some(Some(false)));
    }
}
