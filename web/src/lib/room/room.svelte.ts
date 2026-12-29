/**
 * Reactive room state + commands (the room page's single source of truth).
 *
 * - Fully resynchronised from every `hello` (initial join and every reconnect).
 * - Playback messages with a lower `seq` than the one held are ignored.
 * - play / pause / seek / rate are applied optimistically so controls feel instant; the
 *   server's broadcast (or an `error` echoing the command id) settles them. The server drops
 *   redundant commands silently (ARCHITECTURE §5.4 dedupe), so an optimistic change that no
 *   broadcast confirms within CONFIRM_MS is reverted to the last server state.
 * - Broadcasts carry no command id. The server applies one user's commands in order and never
 *   drops them as stale, so a broadcast of our own change (`by` = us, `cause` = the command)
 *   answers our oldest unanswered command of that kind. While newer commands of ours are still
 *   unanswered it updates the server state but leaves the optimistic state they built alone —
 *   otherwise the answer to the first of three quick seeks would move the picture back.
 *   Everyone else's broadcasts replace the optimistic state at once (first writer wins).
 */
import { CallStore } from '../call/call.svelte';
import { formatDuration } from '../format';
import {
	rooms as roomsApi,
	type ChatMessage,
	type KickReason,
	type Media,
	type Member,
	type PermName,
	type PermOverrides,
	type Playback,
	type PlaybackMessage,
	type QueueAddMode,
	type RoomInfo,
	type RoomMeta,
	type RoomSettings,
	type SelfInfo,
	type ServerMessage,
	type UserRef
} from '../api';
import { ClockSync } from './clock';
import { entryBlock, entryErrorBlock, type EntryBlock } from './entry';
import { RoomConnection, type CloseInfo, type ConnectionState } from './connection';
import { isOwnerLike, isPrivileged, LOCK_REASON, permDefault } from './perms';
import { isReaction, RateWindow, REACTION_SHOW_MS } from './reactions';
import { targetPosition, type SyncState } from './sync';

export type GoneReason =
	| KickReason
	| EntryBlock
	/** we went ourselves (a guest's back arrow): the session is kept */
	| 'left'
	/** a guest ended their visit: signed out, only the link leads back */
	| 'left_for_good';

/** A transient "who did what" notice (DESIGN §6.4), e.g. "Sam paused". */
export type RoomEvent = { id: number; text: string };

export type SyncInfo = {
	state: SyncState;
	/** player - target (s) */
	drift: number | null;
	target: number | null;
};

export type NoticeHandler = (message: string, tone: 'error' | 'info') => void;

/** A reaction floating over the picture (DESIGN §8.3). */
export type FloatingReaction = { id: number; userId: string; emoji: string };

/** The placeholder title the server stores when YouTube's oEmbed lookup failed. */
export const YOUTUBE_PLACEHOLDER_TITLE = 'YouTube video';
const TITLE_MAX = 200;
const MAX_FLOATING = 16;

const CHAT_LIMIT = 300;
const STATUS_MIN_GAP_MS = 260; // ≤ 4 per second
/** Revert an optimistic playback change that no broadcast / error settled within this time. */
export const CONFIRM_MS = 1500;
/** The server ignores a seek this close (s) to the expected position (PROTOCOL §3.3). */
export const SEEK_DEDUPE_S = 0.5;

type PlaybackCommand = 'play' | 'pause' | 'seek' | 'rate';
type PendingCommand = { id: number; t: PlaybackCommand };
const COMMAND_CAUSES = new Set<string>(['play', 'pause', 'seek', 'rate']);

const EMPTY_PLAYBACK: Playback = {
	media: null,
	playing: false,
	position: 0,
	rate: 1,
	at: 0,
	seq: 0
};

let eventId = 1;
let reactionId = 1;

export class RoomStore {
	readonly id: string;
	readonly clock = new ClockSync();
	/** The room's voice / video call. */
	readonly call: CallStore;

	/** 'loading' until the first hello; 'gone' when kicked / banned / deleted / locked. */
	phase = $state<'loading' | 'live' | 'gone'>('loading');
	gone = $state<GoneReason | null>(null);
	connection = $state<ConnectionState>('connecting');
	/** True once a hello arrived at least once (distinguishes first load from reconnects). */
	everJoined = $state(false);

	self = $state<SelfInfo | null>(null);
	room = $state<RoomMeta | null>(null);
	/** What only REST knows: seats, demo, calls, the public link (PRODUCTION §10.1). */
	info = $state<RoomInfo | null>(null);
	members = $state<Member[]>([]);
	playback = $state<Playback>(EMPTY_PLAYBACK);
	queue = $state<Media[]>([]);
	chat = $state<ChatMessage[]>([]);
	bans = $state<UserRef[]>([]);

	/** Reactions floating over the picture right now. */
	reactions = $state<FloatingReaction[]>([]);

	/** Latest "who did what" event for the player chip. */
	event = $state<RoomEvent | null>(null);
	/** Clock / sync figures for the sync pill. */
	latency = $state<number | null>(null);
	offset = $state(0);
	sync = $state<SyncInfo>({ state: 'idle', drift: null, target: null });

	/** Authoritative playback (without optimistic overlay). */
	#server: Playback = EMPTY_PLAYBACK;
	/** Our unanswered playback commands, oldest first (plain bookkeeping, nothing renders it). */
	#pendingPlayback: PendingCommand[] = [];
	#confirmTimer: ReturnType<typeof setTimeout> | null = null;
	#conn: RoomConnection;
	#notice: NoticeHandler;
	#lastStatus: string | null = null;
	#statusTimer: ReturnType<typeof setTimeout> | null = null;
	#statusSentAt = 0;
	#wantedStatus: 'ready' | 'buffering' | 'error' | null = null;
	// eslint-disable-next-line svelte/prefer-svelte-reactivity
	#reported = { ended: new Set<string>(), meta: new Set<string>(), title: new Set<string>() };
	/** Commands whose `error` reply is not shown (best-effort reports). */
	// eslint-disable-next-line svelte/prefer-svelte-reactivity
	#quiet = new Set<number>();
	#reactWindow = new RateWindow();
	// eslint-disable-next-line svelte/prefer-svelte-reactivity
	#reactionTimers = new Set<ReturnType<typeof setTimeout>>();
	#lastCheck = 0;
	#destroyed = false;
	// eslint-disable-next-line svelte/prefer-svelte-reactivity
	#playbackListeners = new Set<() => void>();

	constructor(
		id: string,
		opts: { url: string; notice: NoticeHandler; WebSocketImpl?: typeof WebSocket }
	) {
		this.id = id;
		this.#notice = opts.notice;
		this.call = new CallStore({
			send: (cmd) => this.#conn.send(cmd),
			notice: (message, tone) => this.#notice(message, tone),
			selfUserId: () => this.self?.userId ?? null
		});
		this.#conn = new RoomConnection(
			opts.url,
			{
				message: (m) => this.#onMessage(m),
				state: (s) => {
					this.connection = s;
					if (s !== 'open') this.clock.stop();
					this.call.connectionChanged(s);
				},
				open: () =>
					this.clock.start((c) => {
						this.#conn.send({ t: 'ping', c });
						return this.#conn.connected;
					}),
				close: (info) => void this.#onClose(info)
			},
			{ WebSocketImpl: opts.WebSocketImpl }
		);
		this.clock.subscribe(() => {
			this.latency = this.clock.estimator.lastRtt;
			this.offset = this.clock.estimator.offset;
		});
	}

	/** Asks whether we may come in, then connects; otherwise the room is `gone` with the reason. */
	async enter() {
		const verdict = await this.#lookup({});
		if (this.#destroyed || this.phase === 'gone') return;
		if (verdict) this.#leave(verdict);
		else this.connect();
	}

	connect() {
		this.#conn.connect();
	}

	/** Leaves on our own account: the page shows `reason`, nothing reconnects. */
	leaveRoom(reason: 'left' | 'left_for_good') {
		this.#conn.close();
		this.#leave(reason);
	}

	destroy() {
		this.#destroyed = true;
		this.call.destroy();
		for (const t of this.#reactionTimers) clearTimeout(t);
		this.#reactionTimers.clear();
		this.#conn.close();
		this.clock.stop();
		if (this.#statusTimer) clearTimeout(this.#statusTimer);
		this.#clearPending();
	}

	retryNow() {
		this.#conn.retryNow();
	}

	/** Called by the player whenever authoritative or optimistic playback changes. */
	onPlayback(fn: () => void): () => void {
		this.#playbackListeners.add(fn);
		return () => this.#playbackListeners.delete(fn);
	}

	serverNow = () => this.clock.serverNow();

	/* ---------------------------------------------------------------------------------- */
	/* Derived helpers                                                                    */
	/* ---------------------------------------------------------------------------------- */

	get perms() {
		return this.self?.perms ?? { control: false, queue: false, chat: false, call: false };
	}

	can(p: PermName): boolean {
		return this.perms[p];
	}

	/** Reason to show on a locked control, or null when allowed. */
	lockReason(p: PermName): string | null {
		return this.can(p) ? null : LOCK_REASON[p];
	}

	get privileged(): boolean {
		return !!this.self && isPrivileged(this.self);
	}

	get ownerLike(): boolean {
		return !!this.self && isOwnerLike(this.self);
	}

	get media(): Media | null {
		return this.playback.media;
	}

	/** A demo room: one fixed film (PRODUCTION §6). */
	get demo(): boolean {
		return this.info?.demo ?? false;
	}

	/** Seats; null = unlimited. */
	get capacity(): number | null {
		return this.info?.capacity ?? null;
	}

	/** Voice and video are available here (the owner's plan; always in private mode). */
	get callsAvailable(): boolean {
		return this.info?.calls ?? true;
	}

	memberById(id: string | null | undefined): Member | undefined {
		return id ? this.members.find((m) => m.user.id === id) : undefined;
	}

	nameOf(id: string | null | undefined): string {
		if (!id) return 'Someone';
		if (id === this.self?.userId) return 'You';
		return this.memberById(id)?.user.name ?? 'Someone';
	}

	/** Room position right now (s), from the (possibly optimistic) playback. */
	position(): number {
		return targetPosition(this.playback, this.clock.serverNow());
	}

	/* ---------------------------------------------------------------------------------- */
	/* Incoming messages                                                                  */
	/* ---------------------------------------------------------------------------------- */

	#onMessage(m: ServerMessage) {
		switch (m.t) {
			case 'hello':
				this.clock.seed(m.now);
				this.self = m.self;
				this.room = m.room;
				this.members = m.members;
				this.queue = m.queue;
				this.chat = m.chat.slice(-CHAT_LIMIT);
				this.bans = m.bans;
				// Always accept: after a server restart seq may start lower.
				this.#setServerPlayback(m.playback);
				this.#clearPending();
				this.phase = 'live';
				this.gone = null;
				// Reconnected: seats, calls or the link may have changed meanwhile.
				if (this.everJoined) void this.refreshInfo();
				this.everJoined = true;
				// The server resets our status to idle on a new connection.
				this.#lastStatus = null;
				if (this.#wantedStatus) this.reportStatus(this.#wantedStatus);
				this.#quiet.clear();
				this.call.handle(m);
				return;
			case 'pong':
				this.clock.onPong(m.c, m.s);
				return;
			case 'playback':
				this.#onPlaybackMsg(m);
				return;
			case 'queue':
				this.queue = m.queue;
				return;
			case 'members':
				this.members = m.members;
				return;
			case 'status': {
				const i = this.members.findIndex((x) => x.user.id === m.userId);
				if (i >= 0 && this.members[i].status !== m.status) this.members[i].status = m.status;
				return;
			}
			case 'room': {
				const before = this.room;
				this.room = m.room;
				// A new owner may have another plan; the public link is only in the REST answer.
				if (
					before &&
					(before.ownerId !== m.room.ownerId ||
						before.settings.guestAccess !== m.room.settings.guestAccess)
				) {
					void this.refreshInfo();
				}
				return;
			}
			case 'bans':
				this.bans = m.bans;
				return;
			case 'chat':
				this.chat.push(m.message);
				if (this.chat.length > CHAT_LIMIT) this.chat.splice(0, this.chat.length - CHAT_LIMIT);
				return;
			case 'self':
				this.self = m.self;
				return;
			case 'kicked':
				this.#leave(m.reason);
				return;
			case 'rtc.joined':
			case 'rtc.peer':
			case 'rtc.peer.gone':
			case 'rtc.signal':
			case 'rtc.left':
				this.call.handle(m);
				return;
			case 'reaction':
				this.#onReaction(m.userId, m.emoji);
				return;
			case 'error':
				if (m.re != null && this.#quiet.delete(m.re)) return;
				if (this.call.handle(m)) return;
				if (m.re != null && this.#pendingPlayback.some((p) => p.id === m.re)) {
					// Refused: forget it. Once nothing of ours is in flight, show the server state.
					this.#pendingPlayback = this.#pendingPlayback.filter((p) => p.id !== m.re);
					if (!this.#pendingPlayback.length) {
						this.#clearPending();
						this.#revert();
					}
				}
				this.#notice(m.message, 'error');
				return;
		}
	}

	#onPlaybackMsg(m: PlaybackMessage) {
		if (m.playback.seq < this.#server.seq) return;
		const prev = this.#server;
		const by = m.by;
		const ours = !!by && by === this.self?.userId && this.#answer(m.cause);
		const sameMedia = m.playback.media?.id === prev.media?.id;
		if (ours && this.#pendingPlayback.length) {
			// An older command of ours, answered while newer ones are in flight: keep what they built.
			this.#server = m.playback;
		} else if (!by && m.cause === 'media' && sameMedia && this.#pendingPlayback.length) {
			// The film's details changed (e.g. its subtitles), not its playback.
			this.#server = m.playback;
			this.playback = { ...this.playback, media: m.playback.media };
		} else {
			this.#setServerPlayback(m.playback);
			this.#clearPending();
		}
		if (!by || by === this.self?.userId) {
			if (m.cause === 'ended' && m.playback.media && m.playback.media.id !== prev.media?.id) {
				this.#event(`Up next: ${m.playback.media.title}`);
			}
			return;
		}
		const who = this.nameOf(by);
		const pb = m.playback;
		switch (m.cause) {
			case 'play':
				this.#event(`${who} played`);
				break;
			case 'pause':
				this.#event(`${who} paused`);
				break;
			case 'seek':
				this.#event(`${who} jumped to ${formatDuration(pb.position)}`);
				break;
			case 'rate':
				this.#event(`${who} set speed to ${pb.rate}×`);
				break;
			case 'media':
				if (pb.media && pb.media.id !== prev.media?.id)
					this.#event(`${who} started ${pb.media.title}`);
				break;
			case 'stop':
				this.#event(`${who} stopped playback`);
				break;
		}
	}

	#setServerPlayback(p: Playback) {
		if (p.media?.id !== this.#server.media?.id) {
			this.#reported.ended.clear();
			this.#reported.meta.clear();
		}
		this.#server = p;
		this.playback = p;
		this.#emitPlayback();
	}

	#revert() {
		this.playback = this.#server;
		this.#emitPlayback();
	}

	/**
	 * A broadcast of our own change answers our oldest unanswered command of that kind; older
	 * ones before it were dropped by the server as redundant. False when none matches (the change
	 * came from another tab of ours).
	 */
	#answer(cause: string): boolean {
		if (!COMMAND_CAUSES.has(cause)) return false;
		const i = this.#pendingPlayback.findIndex((p) => p.t === cause);
		if (i < 0) return false;
		this.#pendingPlayback = this.#pendingPlayback.slice(i + 1);
		if (!this.#pendingPlayback.length) this.#clearPending();
		return true;
	}

	#clearPending() {
		this.#pendingPlayback = [];
		if (this.#confirmTimer) clearTimeout(this.#confirmTimer);
		this.#confirmTimer = null;
	}

	#emitPlayback() {
		for (const fn of this.#playbackListeners) fn();
	}

	#event(text: string) {
		this.event = { id: eventId++, text };
	}

	#leave(reason: GoneReason) {
		this.gone = reason;
		this.phase = 'gone';
		this.clock.stop();
		this.call.leave();
	}

	#onReaction(userId: string, emoji: string) {
		const r: FloatingReaction = { id: reactionId++, userId, emoji };
		const list = [...this.reactions, r];
		this.reactions = list.length > MAX_FLOATING ? list.slice(-MAX_FLOATING) : list;
		const t = setTimeout(() => {
			this.#reactionTimers.delete(t);
			this.reactions = this.reactions.filter((x) => x.id !== r.id);
		}, REACTION_SHOW_MS + 250);
		this.#reactionTimers.add(t);
	}

	async #onClose(info: CloseInfo) {
		if (!info.willReconnect) {
			if (this.phase === 'gone') return;
			this.#leave(info.kicked ?? (info.code === 4002 ? 'signed_out' : 'kick'));
			return;
		}
		// An upgrade that never produced `hello` may have been refused: ask REST why.
		if (!info.beforeHello || Date.now() - this.#lastCheck < 4000) return;
		this.#lastCheck = Date.now();
		const verdict = await this.#lookup({ refused: true, everJoined: this.everJoined });
		// It may have worked out in the meantime (or we left).
		if (!verdict || this.#destroyed || this.phase === 'gone' || this.connection === 'open') return;
		this.#conn.close();
		this.#leave(verdict === 'not_found' && this.everJoined ? 'room_deleted' : verdict);
	}

	/** `GET /rooms/:id`: keeps the facts and says what speaks against entering. */
	async #lookup(opts: { refused?: boolean; everJoined?: boolean }): Promise<EntryBlock | null> {
		try {
			const res = await roomsApi.getRoom(this.id);
			this.info = res.room;
			return entryBlock(res, opts);
		} catch (e) {
			// 401 → the API client's handler redirects to sign in; network → keep retrying.
			return entryErrorBlock(e);
		}
	}

	/** Reads the REST facts again; on failure the old ones stay. */
	async refreshInfo() {
		try {
			this.info = (await roomsApi.getRoom(this.id)).room;
		} catch {
			/* the socket tells when something is really wrong */
		}
	}

	/** An answer of `PATCH /rooms/:id` or a link reset. */
	setInfo(info: RoomInfo) {
		this.info = info;
		if (this.room) this.room = { ...this.room, name: info.name, settings: info.settings };
	}

	/* ---------------------------------------------------------------------------------- */
	/* Commands                                                                           */
	/* ---------------------------------------------------------------------------------- */

	#send(cmd: Parameters<RoomConnection['send']>[0]): number | null {
		const id = this.#conn.send(cmd);
		if (id === null && cmd.t !== 'status' && cmd.t !== 'ended' && cmd.t !== 'meta') {
			this.#notice('Not connected. Trying to reconnect…', 'error');
		}
		return id;
	}

	/**
	 * `seq` for a playback command: always the last seq received from the server. The server
	 * drops a command only if someone else changed playback since (PROTOCOL §3.3), so our own
	 * rapid follow-ups (three quick seeks) all apply.
	 */
	#cmdSeq() {
		return this.#server.seq;
	}

	#optimistic(patch: Partial<Playback>) {
		const now = this.clock.serverNow();
		const base = this.playback;
		const position = patch.position ?? targetPosition(base, now);
		this.playback = { ...base, position, at: now, ...patch, seq: base.seq };
		this.#emitPlayback();
	}

	#playbackCmd(
		cmd:
			| { t: 'play'; position: number }
			| { t: 'pause'; position: number }
			| { t: 'seek'; position: number }
			| { t: 'rate'; rate: number },
		patch: Partial<Playback>
	) {
		if (!this.playback.media) return;
		if (!this.can('control')) {
			this.#notice(LOCK_REASON.control, 'info');
			return;
		}
		const seq = this.#cmdSeq();
		const id = this.#send({ ...cmd, seq });
		if (id === null) return;
		this.#pendingPlayback.push({ id, t: cmd.t });
		this.#optimistic(patch);
		// Unconfirmed (deduplicated by the server): fall back to the authoritative state.
		if (this.#confirmTimer) clearTimeout(this.#confirmTimer);
		this.#confirmTimer = setTimeout(() => {
			this.#confirmTimer = null;
			if (!this.#pendingPlayback.length) return;
			this.#pendingPlayback = [];
			this.#revert();
		}, CONFIRM_MS);
	}

	play(position = this.position()) {
		const d = this.playback.media?.duration;
		// Pressing play at the very end restarts from the beginning.
		if (d != null && position >= d - 0.5) position = 0;
		this.#playbackCmd({ t: 'play', position }, { playing: true, position });
	}

	pause(position = this.position()) {
		this.#playbackCmd({ t: 'pause', position }, { playing: false, position });
	}

	togglePlay(position?: number) {
		if (this.playback.playing) this.pause(position);
		else this.play(position);
	}

	seek(position: number) {
		const d = this.playback.media?.duration;
		position = Math.max(0, d != null ? Math.min(position, d) : position);
		// The server would drop it without a broadcast; don't move the overlay either.
		if (Math.abs(position - this.position()) <= SEEK_DEDUPE_S) return;
		this.#playbackCmd({ t: 'seek', position }, { position });
	}

	seekBy(delta: number) {
		this.seek(this.position() + delta);
	}

	setRate(rate: number) {
		const position = this.position();
		this.#playbackCmd({ t: 'rate', rate }, { rate, position });
	}

	/* ---- reports ---------------------------------------------------------------------- */

	/** Player status for the People tab; deduplicated and throttled to ≤ 4 / s. */
	reportStatus(status: 'ready' | 'buffering' | 'error') {
		this.#wantedStatus = status;
		if (status === this.#lastStatus) return;
		const wait = STATUS_MIN_GAP_MS - (Date.now() - this.#statusSentAt);
		if (wait > 0) {
			if (!this.#statusTimer) {
				this.#statusTimer = setTimeout(() => {
					this.#statusTimer = null;
					if (this.#wantedStatus) this.reportStatus(this.#wantedStatus);
				}, wait);
			}
			return;
		}
		if (this.#conn.send({ t: 'status', status }) !== null) {
			this.#lastStatus = status;
			this.#statusSentAt = Date.now();
		}
	}

	reportEnded(mediaId: string) {
		if (this.#reported.ended.has(mediaId) || this.playback.media?.id !== mediaId) return;
		if (this.#conn.send({ t: 'ended', mediaId }) !== null) this.#reported.ended.add(mediaId);
	}

	reportMeta(mediaId: string, duration: number) {
		const m = this.playback.media;
		if (!m || m.id !== mediaId || m.duration != null || this.#reported.meta.has(mediaId)) return;
		if (!Number.isFinite(duration) || duration <= 0) return;
		if (this.#conn.send({ t: 'meta', mediaId, duration }) !== null)
			this.#reported.meta.add(mediaId);
	}

	/**
	 * The YouTube player learned the real title of a video whose oEmbed lookup failed: tell the
	 * server once per media (PROTOCOL §5.3), when we may (`control` or `queue`). An older server refuses the message; that error is
	 * not shown.
	 */
	reportTitle(mediaId: string, title: string) {
		// The server accepts titles only from members who can control or queue.
		if (!this.can('control') && !this.can('queue')) return;
		const m = this.playback.media;
		if (!m || m.id !== mediaId || m.source !== 'youtube') return;
		if (m.title !== YOUTUBE_PLACEHOLDER_TITLE || this.#reported.title.has(mediaId)) return;
		const t = title.trim().slice(0, TITLE_MAX);
		if (!t || t === YOUTUBE_PLACEHOLDER_TITLE) return;
		const id = this.#conn.send({ t: 'meta', mediaId, title: t });
		if (id === null) return;
		this.#reported.title.add(mediaId);
		this.#quiet.add(id);
	}

	/* ---- reactions -------------------------------------------------------------------- */

	/** Milliseconds until another reaction may be sent (client-side limit), 0 = now. */
	reactionWait(): number {
		return this.#reactWindow.waitMs();
	}

	/** Sends a reaction (needs `chat`); false when refused locally. */
	react(emoji: string): boolean {
		if (!isReaction(emoji)) return false;
		if (!this.can('chat')) {
			this.#notice(LOCK_REASON.chat, 'info');
			return false;
		}
		if (!this.#reactWindow.tryHit()) return false;
		return this.#send({ t: 'react', emoji }) !== null;
	}

	/* ---- queue ------------------------------------------------------------------------ */

	#queueCmd(cmd: Parameters<RoomConnection['send']>[0]): boolean {
		if (!this.can('queue')) {
			this.#notice(LOCK_REASON.queue, 'info');
			return false;
		}
		return this.#send(cmd) !== null;
	}

	addUrl(url: string, mode: QueueAddMode) {
		return this.#queueCmd({ t: 'queue.add', url, mode });
	}

	addFile(fileId: string, mode: QueueAddMode) {
		return this.#queueCmd({ t: 'queue.add', fileId, mode });
	}

	removeItem(itemId: string) {
		const before = this.queue;
		if (this.#queueCmd({ t: 'queue.remove', itemId })) {
			this.queue = before.filter((m) => m.id !== itemId);
		}
	}

	moveItem(itemId: string, toIndex: number) {
		const from = this.queue.findIndex((m) => m.id === itemId);
		if (from < 0 || from === toIndex) return;
		if (this.#queueCmd({ t: 'queue.move', itemId, toIndex })) {
			const next = [...this.queue];
			const [item] = next.splice(from, 1);
			next.splice(toIndex, 0, item);
			this.queue = next;
		}
	}

	playItem(itemId: string) {
		this.#queueCmd({ t: 'queue.play', itemId });
	}

	skip() {
		this.#queueCmd({ t: 'queue.next' });
	}

	clearQueue() {
		if (this.#queueCmd({ t: 'queue.clear' })) this.queue = [];
	}

	stop() {
		this.#queueCmd({ t: 'stop' });
	}

	/* ---- chat ------------------------------------------------------------------------- */

	sendChat(text: string): boolean {
		const t = text.trim();
		if (!t) return false;
		if (!this.can('chat')) {
			this.#notice(LOCK_REASON.chat, 'info');
			return false;
		}
		return this.#send({ t: 'chat', text: t.slice(0, 2000) }) !== null;
	}

	/* ---- moderation ------------------------------------------------------------------- */

	kick(userId: string) {
		this.#send({ t: 'member.kick', userId });
	}

	ban(userId: string) {
		this.#send({ t: 'member.ban', userId });
	}

	unban(userId: string) {
		if (this.#send({ t: 'member.unban', userId }) !== null) {
			this.bans = this.bans.filter((b) => b.id !== userId);
		}
	}

	setPerms(userId: string, overrides: Partial<PermOverrides>) {
		if (this.#send({ t: 'member.perms', userId, overrides }) === null) return;
		// Optimistic glyph update; the `members` broadcast settles it.
		const m = this.memberById(userId);
		if (m && this.room) {
			const o = { ...m.overrides, ...overrides };
			m.overrides = o;
			if (m.role === 'member' && !m.isAdmin) {
				const s = this.room.settings;
				const guest = !!m.user.guest;
				m.perms = {
					control: o.control ?? permDefault(s, 'control', guest),
					queue: o.queue ?? permDefault(s, 'queue', guest),
					chat: o.chat ?? permDefault(s, 'chat', guest),
					call: o.call ?? permDefault(s, 'call', guest)
				};
			}
		}
	}

	setRole(userId: string, role: 'moderator' | 'member') {
		this.#send({ t: 'member.role', userId, role });
	}

	transfer(userId: string) {
		this.#send({ t: 'room.transfer', userId });
	}

	updateRoom(patch: { name?: string; settings?: Partial<RoomSettings> }) {
		if (this.#send({ t: 'room.update', ...patch }) === null) return false;
		if (this.room) {
			this.room = {
				...this.room,
				name: patch.name ?? this.room.name,
				settings: { ...this.room.settings, ...patch.settings }
			};
		}
		return true;
	}
}
