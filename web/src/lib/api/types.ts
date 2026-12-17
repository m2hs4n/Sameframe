/**
 * Wire types — a 1:1 transcription of docs/PROTOCOL.md.
 * Times are epoch milliseconds; durations and positions are seconds (floats).
 * If this file and PROTOCOL.md disagree, PROTOCOL.md wins.
 */

/* ------------------------------------------------------------------------------------------ */
/* §1 Shared types                                                                            */
/* ------------------------------------------------------------------------------------------ */

export type Role = 'admin' | 'user';

export type User = {
	id: string;
	username: string;
	displayName: string;
	/** "#rrggbb" */
	avatarColor: string;
	role: Role;
	/** admins: always true */
	canCreateRooms: boolean;
	canUpload: boolean;
	canDownload: boolean;
	canManageLibrary: boolean;
	disabled: boolean;
	createdAt: number;
	lastSeenAt: number | null;
};

/** `name` is the user's displayName. */
export type UserRef = { id: string; name: string; avatarColor: string };

export type RoomSettings = {
	/** shown on everyone's dashboard */
	listed: boolean;
	/** no new joins (existing known members may still enter) */
	locked: boolean;
	defaultControl: boolean;
	defaultQueue: boolean;
	defaultChat: boolean;
	/** microphone / camera */
	defaultCall: boolean;
	autoplayNext: boolean;
};

export type MediaKind = 'video' | 'audio';

export type NowPlaying = { title: string; thumbnail: string | null; kind: MediaKind };

export type RoomInfo = {
	id: string;
	name: string;
	ownerId: string;
	owner: UserRef;
	settings: RoomSettings;
	createdAt: number;
	lastActiveAt: number;
	/** connected users right now */
	online: number;
	nowPlaying: NowPlaying | null;
};

export type MediaSource = 'youtube' | 'file' | 'direct' | 'hls';

export type Media = {
	/** unique per queue entry */
	id: string;
	source: MediaSource;
	kind: MediaKind;
	/** youtube: canonical watch URL; file: "/api/files/{id}/stream" */
	url: string;
	/** youtube video id | file id | null */
	ref: string | null;
	title: string;
	/** absolute URL or "/api/files/{id}/thumb" */
	thumbnail: string | null;
	/** seconds if known */
	duration: number | null;
	addedBy: UserRef;
	addedAt: number;
	/** source "file": the file's tracks; otherwise [] */
	subtitles: Subtitle[];
};

export type Playback = {
	media: Media | null;
	playing: boolean;
	/** seconds, valid at server time `at` */
	position: number;
	/** 0.25 … 3 */
	rate: number;
	/** server epoch ms; may be up to 1500 ms in the future */
	at: number;
	seq: number;
};

export type RoomRole = 'owner' | 'moderator' | 'member';

/** Effective permissions. */
export type Perms = { control: boolean; queue: boolean; chat: boolean; call: boolean };

export type PermName = keyof Perms;

/** Raw per-member overrides; null = follow the room default. */
export type PermOverrides = {
	control: boolean | null;
	queue: boolean | null;
	chat: boolean | null;
	call: boolean | null;
};

export type MemberStatus = 'idle' | 'ready' | 'buffering' | 'error';

export type Member = {
	user: UserRef;
	/** global admins are reported as "owner"-equivalent via isAdmin */
	role: RoomRole;
	isAdmin: boolean;
	/** effective */
	perms: Perms;
	/** raw per-member overrides */
	overrides: PermOverrides;
	status: MemberStatus;
	/** tabs/devices */
	connections: number;
};

/** One participant of the room's call (PROTOCOL §5). */
export type RtcPeer = {
	/** opaque id of one call session (one per user) */
	peerId: string;
	user: UserRef;
	/** microphone on */
	audio: boolean;
	/** camera on */
	video: boolean;
};

export type IceServer = { urls: string | string[]; username?: string; credential?: string };

/** The eight reactions the server accepts (PROTOCOL §5.1). */
export const REACTIONS = ['👍', '❤️', '😂', '😮', '😢', '👏', '🔥', '🎉'] as const;

export type ChatMessage = {
	id: string;
	kind: 'user' | 'system';
	/** null for system */
	user: UserRef | null;
	text: string;
	at: number;
};

export type Folder = {
	id: string;
	parentId: string | null;
	name: string;
	createdBy: UserRef | null;
	createdAt: number;
};

export type FileCompat = 'ok' | 'transcode';
export type FileStatus = 'processing' | 'ready' | 'failed';

export type LibraryFile = {
	id: string;
	folderId: string | null;
	/** display name incl. extension */
	name: string;
	/** bytes */
	size: number;
	mime: string;
	kind: MediaKind;
	duration: number | null;
	width: number | null;
	height: number | null;
	videoCodec: string | null;
	audioCodec: string | null;
	container: string | null;
	/** "transcode": may not play in browsers until converted */
	compat: FileCompat;
	status: FileStatus;
	error: string | null;
	/** "/api/files/{id}/thumb?v=…" or null */
	thumbnail: string | null;
	owner: UserRef | null;
	source: 'upload' | 'download';
	sourceUrl: string | null;
	/** ready tracks, ordered by language then label */
	subtitles: Subtitle[];
	createdAt: number;
};

export type SubtitleOrigin = 'embedded' | 'upload' | 'download';

/** A subtitle track of a library file (PROTOCOL §1, §2.6). */
export type Subtitle = {
	id: string;
	fileId: string;
	/** 1–80 chars, e.g. "English", "فارسی (SDH)" */
	label: string;
	/** BCP 47 tag ("en", "fa", "pt-BR") or null if unknown */
	language: string | null;
	origin: SubtitleOrigin;
	/** "/api/subtitles/{id}.vtt?v=…" */
	url: string;
	createdAt: number;
};

export type DownloadQuality = 'best' | '2160' | '1440' | '1080' | '720' | '480';

export type DownloadStatus =
	| 'held'
	| 'scheduled'
	| 'queued'
	| 'probing'
	| 'downloading'
	| 'processing'
	| 'completed'
	| 'failed'
	| 'cancelled';

export type DownloadJob = {
	id: string;
	url: string;
	title: string | null;
	thumbnail: string | null;
	folderId: string | null;
	quality: DownloadQuality;
	status: DownloadStatus;
	/** 0 … 1 */
	progress: number;
	/** bytes/s */
	speed: number | null;
	/** seconds */
	eta: number | null;
	error: string | null;
	fileId: string | null;
	/** scheduled start */
	startAt: number | null;
	createdBy: UserRef | null;
	createdAt: number;
	startedAt: number | null;
	finishedAt: number | null;
	/** fetch the site's subtitles with the video */
	subtitles: boolean;
};

/* ------------------------------------------------------------------------------------------ */
/* Errors                                                                                     */
/* ------------------------------------------------------------------------------------------ */

export type ErrorCode =
	| 'bad_request'
	| 'wrong_password'
	| 'unauthorized'
	| 'forbidden'
	| 'not_found'
	| 'conflict'
	| 'too_large'
	| 'unsupported_media'
	| 'rate_limited'
	| 'no_cues'
	| 'unavailable'
	| 'internal';

export type ErrorBody = { error: { code: ErrorCode; message: string } };

/* ------------------------------------------------------------------------------------------ */
/* §2 REST payloads                                                                           */
/* ------------------------------------------------------------------------------------------ */

// 2.1 Health
export type Health = { status: 'ok'; version: string };
export type Meta = { version: string; passwordMinLength: number };

// 2.2 Auth
export type LoginBody = { username: string; password: string };
export type UserResponse = { user: User };
export type UpdateMeBody = { displayName?: string; avatarColor?: string };
export type ChangePasswordBody = { current: string; new: string };
export type InviteCheck = { valid: boolean };
export type RegisterBody = {
	code: string;
	username: string;
	password: string;
	displayName?: string;
};

// 2.3 Admin
export type Capabilities = {
	canCreateRooms: boolean;
	canUpload: boolean;
	canDownload: boolean;
	canManageLibrary: boolean;
};

export type CapabilityFlag = keyof Capabilities;

export type CreateUserBody = {
	username: string;
	password: string;
	displayName?: string;
	role?: Role;
} & Partial<Capabilities>;

export type UpdateUserBody = Partial<
	{
		displayName: string;
		role: Role;
		disabled: boolean;
		password: string;
	} & Capabilities
>;

export type Invite = {
	code: string;
	maxUses: number;
	uses: number;
	expiresAt: number;
	createdAt: number;
} & Capabilities;

export type CreateInviteBody = {
	/** default 1 */
	maxUses?: number;
	/** default 168 */
	expiresInHours?: number;
} & Partial<Capabilities>;

export type AdminStats = {
	users: number;
	rooms: number;
	files: number;
	libraryBytes: number;
	diskFreeBytes: number;
	diskTotalBytes: number;
	version: string;
	ffmpegVersion: string;
	ytdlpVersion: string;
};

// 2.4 Rooms
export type RoomsList = { mine: RoomInfo[]; listed: RoomInfo[]; recent: RoomInfo[] };
export type CreateRoomBody = { name: string; settings?: Partial<RoomSettings> };
export type UpdateRoomBody = { name?: string; settings?: Partial<RoomSettings> };
export type RoomResponse = { room: RoomInfo };
export type RoomLookup = { room: RoomInfo; banned: boolean };

// 2.5 Media resolve
export type ResolvedMedia = Pick<
	Media,
	'source' | 'kind' | 'url' | 'ref' | 'title' | 'thumbnail' | 'duration'
>;
export type ResolveResult = { media: ResolvedMedia; embeddable: boolean };

// 2.6 Library
export type LibraryListing = {
	folder: Folder | null;
	breadcrumbs: Folder[];
	folders: Folder[];
	files: LibraryFile[];
};
export type CreateFolderBody = { name: string; parentId: string | null };
export type UpdateFolderBody = { name?: string; parentId?: string | null };
export type UpdateFileBody = { name?: string; folderId?: string | null };
export type UpdateSubtitleBody = { label?: string; language?: string | null };
export type SubtitleUpload = {
	subtitle: Subtitle;
	/** Encoding Standard name, e.g. "UTF-8", "windows-1256" */
	detectedEncoding: string;
	/** the first cue texts */
	preview: string[];
};

// 2.7 Uploads
export type UploadSession = { id: string; received: number; size: number; chunkSize: number };
export type CreateUploadBody = { name: string; size: number; folderId: string | null };

// 2.8 Downloads
export type DownloadProbe = {
	title: string | null;
	thumbnail: string | null;
	duration: number | null;
	isVideo: boolean;
	extractor: string | null;
};
export type CreateDownloadBody = {
	url: string;
	folderId: string | null;
	/** default "1080" */
	quality?: DownloadQuality;
	startAt?: number | null;
	hold?: boolean;
	/** default true: also fetch the subtitles the site offers */
	subtitles?: boolean;
};

// 2.9 Server-sent events
export type SseEventMap = {
	download: DownloadJob;
	'download.removed': { id: string };
	file: LibraryFile;
	'file.removed': { id: string; folderId: string | null };
	/** "this folder's listing changed" */
	folder: { parentId: string | null };
};
export type SseEventName = keyof SseEventMap;

/* ------------------------------------------------------------------------------------------ */
/* §3 Room WebSocket                                                                          */
/* ------------------------------------------------------------------------------------------ */

export type SelfInfo = { userId: string; role: RoomRole; isAdmin: boolean; perms: Perms };

/** The room fields carried in `hello` and `room` messages. */
export type RoomMeta = { id: string; name: string; ownerId: string; settings: RoomSettings };

export type PlaybackCause = 'play' | 'pause' | 'seek' | 'rate' | 'media' | 'ended' | 'stop';

export type KickReason =
	'kick' | 'ban' | 'room_deleted' | 'account_disabled' | 'signed_out' | 'too_many_connections';

export type WsErrorCode =
	'forbidden' | 'bad_request' | 'rate_limited' | 'not_found' | 'unsupported';

// 3.1 Server → client
export type HelloMessage = {
	t: 'hello';
	self: SelfInfo;
	room: RoomMeta;
	members: Member[];
	playback: Playback;
	queue: Media[];
	/** last 100 */
	chat: ChatMessage[];
	/** only for owner/moderator/admin, else [] */
	bans: UserRef[];
	/** who is in the room's call right now (PROTOCOL §5) */
	call: { peers: RtcPeer[]; max: number };
	/** server epoch ms */
	now: number;
};
export type PongMessage = { t: 'pong'; c: number; s: number };
export type PlaybackMessage = {
	t: 'playback';
	playback: Playback;
	/** who caused it (null = server, e.g. auto-advance) */
	by: string | null;
	cause: PlaybackCause;
};
export type QueueMessage = { t: 'queue'; queue: Media[] };
export type MembersMessage = { t: 'members'; members: Member[] };
export type StatusMessage = { t: 'status'; userId: string; status: MemberStatus };
export type RoomMessage = { t: 'room'; room: RoomMeta };
export type BansMessage = { t: 'bans'; bans: UserRef[] };
export type ChatBroadcast = { t: 'chat'; message: ChatMessage };
export type SelfMessage = { t: 'self'; self: SelfInfo };
export type KickedMessage = { t: 'kicked'; reason: KickReason };
export type ErrorMessage = { t: 'error'; code: WsErrorCode; message: string; re?: number };

// §5.2 Calls and reactions
export type RtcLeftReason = 'moved' | 'forbidden' | 'full';
/** Opaque WebRTC signalling for one participant: `{ description }` or `{ candidate }`. */
export type RtcSignalData = {
	description?: { type: RTCSdpType; sdp?: string };
	candidate?: RTCIceCandidateInit;
};
/** Answer to `rtc.join`, to the joining connection only. `peers` excludes yourself. */
export type RtcJoinedMessage = {
	t: 'rtc.joined';
	self: string;
	peers: RtcPeer[];
	iceServers: IceServer[];
};
/** Joined or changed (also reaches the joiner). */
export type RtcPeerMessage = { t: 'rtc.peer'; peer: RtcPeer };
export type RtcPeerGoneMessage = { t: 'rtc.peer.gone'; peerId: string };
export type RtcSignalMessage = { t: 'rtc.signal'; from: string; data: RtcSignalData };
/** Your own call session ended without you asking. */
export type RtcLeftMessage = { t: 'rtc.left'; reason: RtcLeftReason };
export type ReactionMessage = { t: 'reaction'; userId: string; emoji: string };

export type CallMessage =
	RtcJoinedMessage | RtcPeerMessage | RtcPeerGoneMessage | RtcSignalMessage | RtcLeftMessage;

export type ServerMessage =
	| HelloMessage
	| PongMessage
	| PlaybackMessage
	| QueueMessage
	| MembersMessage
	| StatusMessage
	| RoomMessage
	| BansMessage
	| ChatBroadcast
	| SelfMessage
	| KickedMessage
	| ErrorMessage
	| CallMessage
	| ReactionMessage;

// 3.2 Client → server
export type QueueAddMode = 'now' | 'next' | 'last';

type ClientCommand =
	| { t: 'ping'; c: number }
	// playback (needs perms.control)
	| { t: 'play'; position: number; seq: number }
	| { t: 'pause'; position: number; seq: number }
	| { t: 'seek'; position: number; seq: number }
	| { t: 'rate'; rate: number; seq: number }
	// reports (any member)
	| { t: 'status'; status: 'ready' | 'buffering' | 'error' }
	| { t: 'ended'; mediaId: string }
	| { t: 'meta'; mediaId: string; duration?: number; title?: string }
	// queue (needs perms.queue) — exactly one of url / fileId
	| { t: 'queue.add'; url: string; fileId?: never; mode?: QueueAddMode }
	| { t: 'queue.add'; fileId: string; url?: never; mode?: QueueAddMode }
	| { t: 'queue.remove'; itemId: string }
	| { t: 'queue.move'; itemId: string; toIndex: number }
	| { t: 'queue.play'; itemId: string }
	| { t: 'queue.next' }
	| { t: 'queue.clear' }
	| { t: 'stop' }
	// chat (needs perms.chat) — 1–2000 chars
	| { t: 'chat'; text: string }
	// moderation
	| { t: 'member.kick'; userId: string }
	| { t: 'member.ban'; userId: string }
	| { t: 'member.unban'; userId: string }
	| { t: 'member.perms'; userId: string; overrides: Partial<PermOverrides> }
	| { t: 'member.role'; userId: string; role: 'moderator' | 'member' }
	| { t: 'room.transfer'; userId: string }
	| { t: 'room.update'; name?: string; settings?: Partial<RoomSettings> }
	// calls (§5; rtc.join needs perms.call)
	| { t: 'rtc.join'; audio: boolean; video: boolean }
	| { t: 'rtc.leave' }
	| { t: 'rtc.state'; audio: boolean; video: boolean }
	| { t: 'rtc.signal'; to: string; data: RtcSignalData }
	// reactions (needs perms.chat; max 5 per 3 s)
	| { t: 'react'; emoji: string };

/** Every command may carry `id`; it is echoed in `error.re`. */
export type ClientMessage = ClientCommand & { id?: number };

export type ClientMessageType = ClientMessage['t'];

/** WebSocket close codes (§3.3). */
export const WS_CLOSE = {
	/** kicked / banned / deleted — client must not reconnect */
	KICKED: 4001,
	/** session ended */
	SESSION_ENDED: 4002,
	/** server shutting down — client reconnects */
	GOING_AWAY: 1001,
	PROTOCOL_VIOLATION: 1008
} as const;
