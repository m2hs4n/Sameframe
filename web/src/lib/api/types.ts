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
	/** Own user and admin responses; null otherwise (PRODUCTION §10.1). */
	email: string | null;
	/** Came in through a public room link (PRODUCTION §3.3). */
	guest: boolean;
	/** Own user only: the room a guest belongs to (PRODUCTION §10.1); null for accounts. */
	guestRoomId?: string | null;
};

/**
 * `name` is the user's displayName. `guest` (PRODUCTION §10.1) is absent from servers older than
 * the production edition: read it as false.
 */
export type UserRef = { id: string; name: string; avatarColor: string; guest?: boolean };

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
	/** a public link lets people without an account in (PRODUCTION §3.3) */
	guestAccess: boolean;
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
	/** seats (PRODUCTION §5.2); null = unlimited */
	capacity: number | null;
	/** a demo room (PRODUCTION §6) */
	demo: boolean;
	/** the owner's plan ended: nobody can enter (PRODUCTION §4.3) */
	suspended: boolean;
	/** calls are available in this room */
	calls: boolean;
	/** "/g/{token}" — owner and admins only, while guest access is on */
	guestLink: string | null;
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
	| 'internal'
	// PRODUCTION §10
	| 'plan_required'
	| 'quota_exceeded'
	| 'limit_reached'
	| 'room_full'
	| 'signup_closed'
	| 'bad_gateway';

/** `field` names the offending field on some 400 / 409 answers (PRODUCTION §10.2, §10.4). */
export type ErrorBody = { error: { code: ErrorCode; message: string; field?: string } };

/* ------------------------------------------------------------------------------------------ */
/* §2 REST payloads                                                                           */
/* ------------------------------------------------------------------------------------------ */

// 2.1 Health
export type Health = { status: 'ok'; version: string };
export type Meta = {
	version: string;
	passwordMinLength: number;
	mode?: SiteMode;
	/** PRODUCTION §10.1; absent = a self-hosted or older server */
	edition?: Edition;
};

// 2.2 Auth
/** `username` may also be an e-mail address (PRODUCTION §10.1). */
export type LoginBody = { username: string; password: string };
export type UserResponse = { user: User };
/** A new `email` needs the current `password` (PRODUCTION §10.1). */
export type UpdateMeBody = {
	displayName?: string;
	avatarColor?: string;
	email?: string;
	password?: string;
};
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
	/** PRODUCTION §10.4 */
	email?: string | null;
} & Partial<Capabilities>;

export type UpdateUserBody = Partial<
	{
		displayName: string;
		role: Role;
		disabled: boolean;
		password: string;
		/** PRODUCTION §10.4: `null` clears it (private mode) */
		email: string | null;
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
	/** PRODUCTION §10.4 — absent from servers before the production edition */
	mode?: SiteMode;
	/** `SAMEFRAME_PUBLIC_URL` is set */
	publicUrl?: boolean;
	subscribers?: number;
	pendingOrders?: number;
	guests?: number;
	revenue?: Revenue[];
};

/** Paid orders of one currency (PRODUCTION §10.4). */
export type Revenue = { currency: string; last30Minor: number; totalMinor: number };

// 2.4 Rooms
export type RoomsList = { mine: RoomInfo[]; listed: RoomInfo[]; recent: RoomInfo[] };
export type CreateRoomBody = { name: string; settings?: Partial<RoomSettings> };
export type UpdateRoomBody = { name?: string; settings?: Partial<RoomSettings> };
export type RoomResponse = { room: RoomInfo };
export type RoomLookup = {
	room: RoomInfo;
	banned: boolean;
	/** every seat is taken (PRODUCTION §5.2) */
	full?: boolean;
};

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
	| 'kick'
	| 'ban'
	| 'room_deleted'
	| 'account_disabled'
	| 'signed_out'
	| 'too_many_connections'
	| 'guest_access_off';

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

/* ------------------------------------------------------------------------------------------ */
/* Production edition (docs/PRODUCTION.md)                                                    */
/* ------------------------------------------------------------------------------------------ */

export type SiteMode = 'private' | 'production';

/** Which build the server is; a server that does not say is the self-hosted edition. */
export type Edition = 'self-hosted' | 'production';

/** §4.1 */
export type Plan = {
	id: string;
	/** 1–40 */
	name: string;
	/** 0–200, one line under the name */
	description: string;
	/** 0–8 extra lines for the pricing card */
	perks: string[];
	/** integer ≥ 0 in the currency's smallest unit; 0 = free plan */
	priceMinor: number;
	/** ISO 4217, upper case */
	currency: string;
	/** 0 = never expires */
	periodDays: number;
	/** 0 = no storage (streaming only); 1 MB = 2^20 bytes */
	storageMb: number;
	/** people in one room at once, the owner included */
	maxViewers: number;
	/** rooms owned */
	maxRooms: number;
	downloads: boolean;
	calls: boolean;
	publicLinks: boolean;
	/** on the pricing page and buyable */
	visible: boolean;
	/** "Most popular"; at most one plan */
	highlight: boolean;
	sort: number;
	createdAt: number;
	/** admin responses only: active subscriptions */
	subscribers?: number;
};

/** §4.2 */
export type Limits = {
	storageBytes: number;
	maxViewers: number;
	maxRooms: number;
	downloads: boolean;
	calls: boolean;
	publicLinks: boolean;
};

/** §4.2 — one per user at most; a copy of the plan's limits taken when it was paid. */
export type Subscription = {
	/** null if the plan was deleted since */
	planId: string | null;
	planName: string;
	limits: Limits;
	startedAt: number;
	/** null = never */
	expiresAt: number | null;
	/** expiresAt === null || expiresAt > now (at the time of the response) */
	active: boolean;
};

/** §10.3 */
export type Account = {
	email: string | null;
	/** the last one, also when expired; null = never had one */
	subscription: Subscription | null;
	/** what applies now; null = unlimited (private mode, admins) */
	limits: Limits | null;
	usage: { storageBytes: number; rooms: number };
	/** the operator's text for manual payments; "" when off or in private mode */
	paymentInstructions: string;
};

export type OrderProvider = 'free' | 'manual' | 'voucher' | 'stripe' | 'admin';
export type OrderStatus = 'pending' | 'paid' | 'cancelled';

/** §7 */
export type Order = {
	id: string;
	planId: string | null;
	planName: string;
	amountMinor: number;
	currency: string;
	periodDays: number;
	provider: OrderProvider;
	status: OrderStatus;
	/** manual: what the buyer typed; voucher: the code; stripe: the Checkout Session id */
	reference: string | null;
	/** admin only */
	note: string | null;
	createdAt: number;
	paidAt: number | null;
	/** admin responses only */
	user?: UserRef & { username: string; email: string | null };
};

/** §8 — `GET /site`, public. */
export type SiteInfo = {
	mode: SiteMode;
	edition: Edition;
	version: string;
	passwordMinLength: number;
	siteName: string;
	tagline: string;
	/** "" = built-in copy */
	heroTitle: string;
	/** "" = built-in copy */
	heroText: string;
	showGithub: boolean;
	githubUrl: string;
	contact: string;
	/** false in private mode */
	signupOpen: boolean;
	/** a demo is set and enabled */
	demo: boolean;
	hasTerms: boolean;
	hasPrivacy: boolean;
	payments: { manual: boolean; stripe: boolean };
	/** visible plans by sort, then price; [] in private mode */
	plans: Plan[];
	/**
	 * Whether room owners may use public links: the site setting in private mode, `true` in
	 * production mode (the plan decides). Absent from older servers, where only admins can tell
	 * (`GET /admin/site`).
	 */
	guestLinks?: boolean;
};

export type LegalDoc = 'terms' | 'privacy';
export type LegalText = { text: string };

export type SignupBody = {
	username: string;
	email: string;
	password: string;
	displayName?: string;
};

/** `GET /guest/:token` */
export type GuestLookup = {
	room: { id: string; name: string; owner: UserRef; online: number; capacity: number | null };
	full: boolean;
};
export type GuestJoin = { user: User; roomId: string };

export type OrdersList = { orders: Order[] };
export type CreateOrderBody = { planId: string; provider?: 'manual' | 'stripe' };
export type CreatedOrder = { order: Order; checkoutUrl?: string };
export type OrderResponse = { order: Order };
export type RedeemResult = { order: Order; account: Account };
export type DemoResult = { roomId: string };

/* Admin (PRODUCTION §10.4) ------------------------------------------------------------------ */

export type DemoMedia = { kind: 'url'; url: string } | { kind: 'file'; fileId: string };

/** §8 — stored settings, `GET/PATCH /admin/site`. */
export type SiteSettings = {
	siteName: string;
	tagline: string;
	heroTitle: string;
	heroText: string;
	showGithub: boolean;
	contact: string;
	signupOpen: boolean;
	manualPayments: boolean;
	paymentInstructions: string;
	demo: { enabled: boolean; media: DemoMedia | null; seats: number };
	terms: string;
	privacy: string;
	guestLinks: boolean;
};
export type SiteSettingsPatch = Partial<Omit<SiteSettings, 'demo'>> & {
	demo?: Partial<SiteSettings['demo']>;
};
export type SiteSettingsResponse = { settings: SiteSettings };

/** `POST /admin/plans` body; `PATCH` takes any part of it. */
export type PlanBody = Omit<Plan, 'id' | 'createdAt' | 'subscribers'>;
export type PlanResponse = { plan: Plan };
export type PlansList = { plans: Plan[] };

/** §7.3 */
export type Voucher = {
	code: string;
	planId: string | null;
	planName: string;
	/** null = the plan's period */
	periodDays: number | null;
	maxUses: number;
	uses: number;
	expiresAt: number | null;
	note: string | null;
	createdAt: number;
};
export type CreateVouchersBody = {
	planId: string;
	/** 1–500, default 1 */
	count?: number;
	/** default 1 */
	maxUses?: number;
	periodDays?: number;
	expiresInDays?: number;
	note?: string;
};
export type VouchersList = { vouchers: Voucher[] };

/** Admin responses that carry a user (§10.4); the extra fields are absent from older servers. */
export type AdminUser = User & { subscription?: Subscription | null; storageBytes?: number };

/** `POST /admin/users/:id/subscription`; `expiresAt` omitted = the plan's period from now. */
export type SetSubscriptionBody = { planId: string | null; expiresAt?: number | null };

export type AdminOrdersQuery = { status?: OrderStatus; q?: string };
