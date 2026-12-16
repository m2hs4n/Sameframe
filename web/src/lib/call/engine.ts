/**
 * The room's voice / video call (ARCHITECTURE §15, PROTOCOL §5) — framework-free.
 *
 * - Mesh: on `rtc.joined` one `PeerLink` per listed participant, each sending an offer;
 *   people who were already in the call only answer (their link is created by the first
 *   signal of the newcomer). Signals are accepted only from participants in the server's
 *   roster.
 * - Local media: the microphone and camera are captured only when switched on. Mic mute keeps
 *   the track and disables it; camera off stops the track (the light goes off). Either is a
 *   `replaceTrack` on every link plus one `rtc.state` — never a renegotiation.
 * - Every captured track passes `#admit`: it is kept only when the call attempt that asked for
 *   it is still the current one, nothing newer replaced the request and that device is still
 *   wanted; otherwise it is stopped at once. Replacing a track always stops the old one. While
 *   a capture of one kind is pending, toggles of that kind only change what is wanted; the
 *   pending capture settles it (no second prompt, no second track).
 * - Join replies: the server answers `rtc.join`s in order, so the replies are matched to the
 *   joins sent on this socket; one that belongs to a superseded join (join → leave → join
 *   within one round trip) is ignored, and so is the end of that stale session.
 * - Call-control budget: `rtc.join` / `rtc.leave` / `rtc.state` are limited by the server
 *   (PROTOCOL §5.3); `rtc.state` is coalesced and deferred so normal use never hits the limit.
 * - Teardown: `rtc.peer.gone` closes that link; `rtc.left`, `leave()` and `destroy()` close
 *   everything and stop every local track.
 * - Reconnects: the server ends the session when the socket closes, so when the room's socket
 *   drops the links are closed (local tracks kept) and the next `hello` re-joins with the same
 *   mic / camera state. A full page reload starts idle: joining again needs a click.
 */
import type {
	ErrorMessage,
	IceServer,
	RtcLeftReason,
	RtcPeer,
	RtcSignalData,
	ServerMessage
} from '../api/types';
import {
	audioConstraints,
	callSupport,
	mediaErrorKind,
	videoBitrate,
	videoConstraints,
	type CallErrorKind
} from './media';
import { PeerLink, type LinkState } from './peer';
import { CallPrefs, type DeviceKind } from './prefs';

export type CallPhase =
	/** Not in the call. */
	| 'idle'
	/** Waiting for the browser's camera / microphone prompt. */
	| 'asking'
	/** `rtc.join` sent, waiting for `rtc.joined`. */
	| 'joining'
	| 'in'
	/** The room's socket dropped while in the call; re-joins on the next `hello`. */
	| 'reconnecting';

export type CallCommand =
	| { t: 'rtc.join'; audio: boolean; video: boolean }
	| { t: 'rtc.leave' }
	| { t: 'rtc.state'; audio: boolean; video: boolean }
	| { t: 'rtc.signal'; to: string; data: RtcSignalData };

export type DeviceOption = { id: string; label: string };

type MediaDevicesLike = Pick<MediaDevices, 'getUserMedia' | 'enumerateDevices'> &
	Partial<Pick<MediaDevices, 'addEventListener' | 'removeEventListener'>>;

export type CallEngineDeps = {
	/** Sends over the room socket; returns the command id, or null when not connected. */
	send: (cmd: CallCommand) => number | null;
	notice?: (message: string, tone: 'error' | 'info') => void;
	prefs?: CallPrefs;
	/* Browser seams (default: the globals, looked up when needed). */
	Peer?: typeof RTCPeerConnection;
	MediaStreamImpl?: typeof MediaStream;
	mediaDevices?: MediaDevicesLike;
	/** Whether camera / microphone are available at all (secure origin). */
	supported?: () => boolean;
	restartDelayMs?: number;
	/** Per-link time to reach "connected" before it counts as failed. */
	connectTimeoutMs?: number;
	now?: () => number;
	log?: (msg: string, e?: unknown) => void;
};

type Kind = 'mic' | 'camera';

/** Server limits for call-control messages (PROTOCOL §5.3). */
export const CONTROL_LIMIT = 10;
export const CONTROL_WINDOW_MS = 5000;
export const JOIN_LIMIT = 6;
export const JOIN_WINDOW_MS = 10_000;
/** Slots kept free for joins and leaves: `rtc.state` waits when only these are left. */
const STATE_RESERVE = 2;

export const RATE_TEXT = 'Too many attempts. Wait a few seconds.';
export const ICE_TEXT =
	'Couldn’t set up the call connection. The server’s ICE / TURN settings look wrong — ask the admin to check them.';

export const LEFT_TEXT: Record<RtcLeftReason, string> = {
	moved: 'You joined the call from another tab or device.',
	forbidden: 'You’re no longer allowed to use mic and camera in this room.',
	full: 'The call is full.'
};

const LOST_TEXT: Record<'mic' | 'camera', [switched: string, off: string]> = {
	mic: [
		'Your microphone was disconnected. Switched to the default one.',
		'Your microphone was disconnected.'
	],
	camera: [
		'Your camera was disconnected. Switched to the default one.',
		'Your camera was disconnected.'
	]
};

export class CallEngine {
	phase: CallPhase = 'idle';
	error: CallErrorKind | null = null;
	/** A more specific explanation for `error` (shown instead of the generic text). */
	errorDetail: string | null = null;
	/** Everyone in the room's call according to the server (by peerId), us included. */
	readonly roster = new Map<string, RtcPeer>();
	max = 8;
	/** Our peerId while in the call. */
	selfId: string | null = null;
	readonly links = new Map<string, PeerLink>();
	/** Microphone track (kept while muted, disabled). */
	mic: MediaStreamTrack | null = null;
	/** Camera track (stopped and dropped when the camera is off). */
	cam: MediaStreamTrack | null = null;
	/** What we announce (and what the server lists for us). */
	audio = false;
	video = false;
	/** Our own camera picture, for the self tile. */
	preview: MediaStream | null = null;
	devices: Record<DeviceKind, DeviceOption[]> = { mic: [], camera: [], speaker: [] };
	readonly prefs: CallPrefs;

	#d: CallEngineDeps;
	#iceServers: RTCIceServer[] = [];
	#listeners = new Set<() => void>();
	#destroyed = false;
	#watchingDevices = false;

	/* Local media. */
	/** The call attempt; bumped whenever one ends, so late continuations can tell. */
	#session = 0;
	/** What the user wants right now (mic: on = unmuted). */
	#want: Record<Kind, boolean> = { mic: false, camera: false };
	/** The capture of each kind in flight (never rejects). */
	#inflight: Record<Kind, Promise<void> | null> = { mic: null, camera: null };
	/** Capture requests per kind: a newer one supersedes an older one. */
	#gen: Record<Kind, number> = { mic: 0, camera: 0 };
	/** Device switches per kind: only the latest choice is applied. */
	#switches: Record<Kind, number> = { mic: 0, camera: 0 };

	/* Join bookkeeping (per socket). */
	/** `rtc.join` ids sent on this socket and not answered yet, oldest first. */
	#joins: number[] = [];
	/** The join of the current attempt (null once answered, or when there is none). */
	#joinId: number | null = null;
	#leaveSent = false;
	/** Our own peerIds of sessions that came from superseded joins. */
	#staleSelf = new Set<string>();
	/** Recent call-control command ids → kind (to route `error re`). */
	#ctl = new Map<number, 'rtc.join' | 'rtc.leave' | 'rtc.state'>();
	/** Send times of call-control commands on this socket. */
	#ctlTimes: number[] = [];
	/** Send times of our joins (the server also limits them per user). */
	#joinTimes: number[] = [];
	/** The `audio`/`video` the server last heard from us. */
	#sentState: string | null = null;
	#stateTimer: ReturnType<typeof setTimeout> | null = null;
	#leaveTimer: ReturnType<typeof setTimeout> | null = null;

	constructor(deps: CallEngineDeps) {
		this.#d = deps;
		this.prefs = deps.prefs ?? new CallPrefs();
	}

	/* ---------------------------------------------------------------------------------- */
	/* Public API                                                                         */
	/* ---------------------------------------------------------------------------------- */

	onChange(fn: () => void): () => void {
		this.#listeners.add(fn);
		return () => this.#listeners.delete(fn);
	}

	get supported(): boolean {
		return this.#d.supported ? this.#d.supported() : callSupport() === 'ok';
	}

	/** In the call or on the way in (anything but idle). */
	get active(): boolean {
		return this.phase !== 'idle';
	}

	/** Remote participants (the roster without us). */
	get others(): RtcPeer[] {
		return [...this.roster.values()].filter((p) => p.peerId !== this.selfId);
	}

	linkState(peerId: string): LinkState | null {
		return this.links.get(peerId)?.state ?? null;
	}

	/** Joins the room's call, capturing only what is switched on. */
	async join(want: { audio: boolean; video: boolean }): Promise<void> {
		if (this.#destroyed || this.phase !== 'idle') return;
		if (!this.supported) {
			this.error = 'insecure';
			this.#emit();
			return;
		}
		if (this.#joinWait() > 0) {
			this.error = 'rate_limited';
			this.errorDetail = null;
			this.#emit();
			return;
		}
		this.#clearLeaveRetry();
		this.error = null;
		this.errorDetail = null;
		const session = this.#session;
		this.#want = { mic: want.audio, camera: want.video };
		this.audio = want.audio;
		this.video = want.video;
		this.phase = want.audio || want.video ? 'asking' : 'joining';
		this.#emit();
		if (want.audio || want.video) {
			const capture = this.#captureForJoin(session, want.audio, want.video);
			const settled = capture.then(
				() => {},
				() => {}
			);
			if (want.audio) this.#busy('mic', settled);
			if (want.video) this.#busy('camera', settled);
			try {
				await capture;
			} catch (e) {
				if (!this.#stale(session)) {
					this.#end(null);
					this.error = mediaErrorKind(e);
					this.#emit();
				}
				return;
			}
			// Left (or destroyed) while the prompt was open: #admit already stopped the tracks.
			if (this.#stale(session)) return;
			// What failed (the camera alone may) is off now.
			this.#want = { mic: this.#want.mic && !!this.mic, camera: !!this.cam };
			this.audio = this.#want.mic;
			this.video = !!this.cam;
			this.phase = 'joining';
		}
		this.#watchDevices();
		void this.refreshDevices();
		this.#sendJoin();
		this.#emit();
	}

	/** Leaves the call (our choice). */
	leave() {
		if (this.phase === 'idle') return;
		if (this.phase === 'in' || this.phase === 'joining') this.#sendLeave();
		this.#end(null);
	}

	async setMic(on: boolean): Promise<void> {
		if (!this.active) return;
		const session = this.#session;
		this.#want.mic = on;
		if (on && !this.mic) await this.#ensure('mic');
		if (this.#stale(session)) return;
		await this.#applyLocal();
	}

	async setCamera(on: boolean): Promise<void> {
		if (!this.active) return;
		const session = this.#session;
		this.#want.camera = on;
		if (on && !this.cam) await this.#ensure('camera');
		else if (!on && this.cam) this.#install('camera', null);
		if (this.#stale(session)) return;
		await this.#applyLocal();
	}

	/** Whether a microphone / camera capture is in flight (the toggle shows it). */
	pending(kind: Kind): boolean {
		return this.#inflight[kind] !== null;
	}

	/** What the user asked for last (a capture may still be on its way). */
	wants(kind: Kind): boolean {
		return this.#want[kind];
	}

	/** Tile action after a failed connection. */
	retry(peerId: string) {
		this.links.get(peerId)?.retry();
	}

	/** Switches the microphone / camera (live when in use) or remembers the speaker. */
	async selectDevice(kind: DeviceKind, id: string | null): Promise<void> {
		this.prefs.setDevice(kind, id);
		this.#emit();
		if (kind === 'speaker') return;
		const session = this.#session;
		const ticket = ++this.#switches[kind];
		// One capture of a kind at a time: let the one in flight settle first.
		for (let busy = this.#inflight[kind]; busy; busy = this.#inflight[kind]) {
			await busy;
			if (this.#stale(session) || ticket !== this.#switches[kind]) return;
		}
		const current = kind === 'mic' ? this.mic : this.cam;
		if (!current || this.#stale(session)) return;
		const still = () => (kind === 'mic' ? this.mic === current : this.cam === current);
		const run = (async () => {
			try {
				const track = await this.#acquire(kind, () => this.#capture(kind, id), still);
				if (!track) return;
				this.#install(kind, track);
				await this.#pushTracks();
			} catch (e) {
				if (!this.#stale(session) && still())
					this.#d.notice?.(kind === 'mic' ? micError(e) : cameraError(e), 'error');
			}
		})();
		this.#busy(kind, run);
		await run;
		if (!this.#stale(session)) this.#emit();
	}

	async refreshDevices(): Promise<void> {
		const md = this.#mediaDevices();
		if (!md?.enumerateDevices) return;
		let list: MediaDeviceInfo[];
		try {
			list = await md.enumerateDevices();
		} catch {
			return;
		}
		if (this.#destroyed) return;
		const pick = (kind: MediaDeviceKind, noun: string) =>
			list
				.filter((d) => d.kind === kind && d.deviceId && d.deviceId !== 'default')
				.map((d, i) => ({ id: d.deviceId, label: d.label || `${noun} ${i + 1}` }));
		this.devices = {
			mic: pick('audioinput', 'Microphone'),
			camera: pick('videoinput', 'Camera'),
			speaker: pick('audiooutput', 'Speaker')
		};
		// A device in use that is gone (unplugged): fall back to the default one.
		for (const kind of ['mic', 'camera'] as const) {
			const t = kind === 'mic' ? this.mic : this.cam;
			const used = t?.getSettings?.().deviceId;
			if (t && used && used !== 'default' && !this.devices[kind].some((d) => d.id === used))
				void this.#deviceLost(kind);
		}
		this.#emit();
	}

	/** Leaves and stops listening (room left, component destroyed). */
	destroy() {
		this.leave();
		this.#destroyed = true;
		this.#clearLeaveRetry();
		if (this.#watchingDevices) {
			this.#mediaDevices()?.removeEventListener?.('devicechange', this.#onDeviceChange);
			this.#watchingDevices = false;
		}
		this.#listeners.clear();
	}

	/* ---------------------------------------------------------------------------------- */
	/* Room socket                                                                        */
	/* ---------------------------------------------------------------------------------- */

	/** Feeds a room message; returns true when it was a call message. */
	handle(m: ServerMessage): boolean {
		switch (m.t) {
			case 'hello':
				this.roster.clear();
				for (const p of m.call?.peers ?? []) this.roster.set(p.peerId, p);
				this.max = m.call?.max ?? this.max;
				// A new socket: nothing sent on the old one will be answered.
				this.#resetSocket();
				if (this.phase === 'reconnecting' || this.phase === 'in' || this.phase === 'joining') {
					// Our old session ended with the old socket. Join again.
					this.#closeLinks();
					this.selfId = null;
					this.phase = 'joining';
					this.#sendJoin();
				}
				this.#emit();
				return false;
			case 'rtc.joined': {
				const id = this.#joins.shift();
				if (id !== undefined) this.#ctl.delete(id);
				if (id === undefined || id !== this.#joinId || this.phase !== 'joining') {
					// The answer to a join we no longer want: that session is not ours to use.
					this.#staleSelf.add(m.self);
					this.roster.delete(m.self);
					// Nothing newer replaces it on the server and we haven't ended it yet: end it.
					if (this.phase === 'idle' && !this.#joins.length && !this.#leaveSent) this.#sendLeave();
					this.#emit();
					return true;
				}
				this.#onJoined(m.self, m.peers, m.iceServers);
				return true;
			}
			case 'rtc.peer':
				if (this.#staleSelf.has(m.peer.peerId)) return true;
				this.roster.set(m.peer.peerId, m.peer);
				this.#emit();
				return true;
			case 'rtc.peer.gone':
				this.roster.delete(m.peerId);
				if (this.#staleSelf.delete(m.peerId)) {
					this.#emit();
					return true;
				}
				if (m.peerId === this.selfId && this.phase === 'in') {
					// Our session ended on the server without an rtc.left.
					this.#end(null);
					return true;
				}
				this.#dropLink(m.peerId);
				this.#emit();
				return true;
			case 'rtc.signal':
				this.#onSignal(m.from, m.data);
				return true;
			case 'rtc.left':
				if (m.reason === 'full') {
					// The answer to a join: only the current one counts.
					const id = this.#joins.shift();
					if (id !== undefined) this.#ctl.delete(id);
					if (id === undefined || id !== this.#joinId) return true;
				}
				if (this.phase === 'idle') return true;
				this.#end(m.reason);
				return true;
			case 'error':
				return this.#onError(m);
			default:
				return false;
		}
	}

	/** The room socket changed state. */
	connectionChanged(state: 'connecting' | 'open' | 'reconnecting' | 'closed') {
		if (state === 'closed') {
			this.leave();
			return;
		}
		if (state === 'open') return;
		this.#resetSocket();
		if (this.phase === 'in' || this.phase === 'joining') {
			this.#closeLinks();
			this.selfId = null;
			this.phase = 'reconnecting';
			this.#emit();
		}
	}

	/* ---------------------------------------------------------------------------------- */
	/* Internals                                                                          */
	/* ---------------------------------------------------------------------------------- */

	#emit() {
		for (const fn of this.#listeners) {
			try {
				fn();
			} catch (e) {
				this.#d.log?.('listener failed', e);
			}
		}
	}

	#mediaDevices(): MediaDevicesLike | undefined {
		return (
			this.#d.mediaDevices ??
			(typeof navigator !== 'undefined' ? navigator.mediaDevices : undefined)
		);
	}

	#now() {
		return (this.#d.now ?? Date.now)();
	}

	/** Entries of `times` within the last `windowMs` (older ones are dropped). */
	#recent(times: number[], windowMs: number): number {
		const since = this.#now() - windowMs;
		while (times.length && times[0] <= since) times.shift();
		return times.length;
	}

	/** Milliseconds until `times` has fewer than `max` entries in the window, 0 = now. */
	#wait(times: number[], windowMs: number, max: number): number {
		const n = this.#recent(times, windowMs);
		return n < max ? 0 : times[n - max] + windowMs - this.#now() + 1;
	}

	/** 0 when a join may be sent now (one slot is always kept for the leave). */
	#joinWait(): number {
		return Math.max(
			this.#wait(this.#joinTimes, JOIN_WINDOW_MS, JOIN_LIMIT),
			this.#wait(this.#ctlTimes, CONTROL_WINDOW_MS, CONTROL_LIMIT - 1)
		);
	}

	#control(cmd: Extract<CallCommand, { t: 'rtc.join' | 'rtc.leave' | 'rtc.state' }>) {
		const id = this.#d.send(cmd);
		if (id === null) return null;
		this.#ctlTimes.push(this.#now());
		this.#ctl.set(id, cmd.t);
		if (this.#ctl.size > 64) this.#ctl.delete(this.#ctl.keys().next().value!);
		return id;
	}

	/** Forgets what was sent on the old socket (its replies will never come). */
	#resetSocket() {
		this.#joins = [];
		this.#joinId = null;
		this.#staleSelf.clear();
		this.#ctl.clear();
		this.#ctlTimes = [];
		this.#sentState = null;
		this.#leaveSent = false;
		this.#clearLeaveRetry();
	}

	#sendJoin() {
		const id = this.#control({ t: 'rtc.join', audio: this.audio, video: this.video });
		if (id === null) {
			// Not connected: the next hello joins.
			this.#joinId = null;
			this.phase = 'reconnecting';
			return;
		}
		this.#joins.push(id);
		this.#joinId = id;
		this.#leaveSent = false;
		this.#joinTimes.push(this.#now());
		this.#sentState = stateKey(this.audio, this.video);
	}

	#sendLeave() {
		this.#control({ t: 'rtc.leave' });
		this.#joinId = null;
		this.#leaveSent = true;
	}

	#clearLeaveRetry() {
		if (this.#leaveTimer) clearTimeout(this.#leaveTimer);
		this.#leaveTimer = null;
	}

	/** Tells the server our mic / camera; coalesced, and deferred when the budget is low. */
	#sendState() {
		if (this.phase !== 'in' || this.#stateTimer) return;
		const key = stateKey(this.audio, this.video);
		if (key === this.#sentState) return;
		const wait = this.#wait(this.#ctlTimes, CONTROL_WINDOW_MS, CONTROL_LIMIT - STATE_RESERVE);
		if (wait > 0) {
			this.#deferState(wait);
			return;
		}
		if (this.#control({ t: 'rtc.state', audio: this.audio, video: this.video }) !== null)
			this.#sentState = key;
	}

	#deferState(ms: number) {
		if (this.#stateTimer) clearTimeout(this.#stateTimer);
		this.#stateTimer = setTimeout(() => {
			this.#stateTimer = null;
			this.#sendState();
		}, ms);
	}

	#onJoined(self: string, peers: RtcPeer[], iceServers: IceServer[]) {
		this.selfId = self;
		this.#joinId = null;
		this.#iceServers = iceServers.map((s) => ({ ...s }));
		this.phase = 'in';
		for (const p of peers) this.roster.set(p.peerId, p);
		try {
			for (const p of peers) if (p.peerId !== self) this.#link(p.peerId, true);
		} catch (e) {
			this.#linkFailed(e);
			return;
		}
		this.#applyBitrates();
		// Mic / camera changed while the join was on its way.
		this.#sendState();
		this.#emit();
	}

	#onSignal(from: string, data: RtcSignalData) {
		// Only participants the server lists, and only while we are in the call.
		if (this.phase !== 'in' || !this.selfId || from === this.selfId) return;
		if (!this.roster.has(from) || !data || typeof data !== 'object') return;
		let link = this.links.get(from);
		if (!link) {
			try {
				link = this.#link(from, false);
			} catch (e) {
				this.#linkFailed(e);
				return;
			}
		}
		void link.signal(data);
	}

	/** A connection could not even be created (bad ICE server entry): end the call. */
	#linkFailed(e: unknown) {
		this.#d.log?.('RTCPeerConnection failed', e);
		this.#sendLeave();
		this.#end(null);
		this.error = 'failed';
		this.errorDetail = ICE_TEXT;
		this.#d.notice?.(ICE_TEXT, 'error');
		this.#emit();
	}

	#onError(m: ErrorMessage): boolean {
		if (m.re == null) return false;
		const kind = this.#ctl.get(m.re);
		if (!kind) return false;
		this.#ctl.delete(m.re);
		const limited = m.code === 'rate_limited';
		if (kind === 'rtc.join') {
			const i = this.#joins.indexOf(m.re);
			if (i >= 0) this.#joins.splice(0, i + 1);
			// A superseded join: nothing to undo.
			if (m.re !== this.#joinId) return true;
			this.#joinId = null;
			this.#end(null);
			this.error = m.code === 'forbidden' ? 'forbidden' : limited ? 'rate_limited' : 'failed';
			this.#emit();
			return m.code === 'forbidden' || limited;
		}
		if (!limited) return false;
		if (kind === 'rtc.state') {
			// The server still shows the old state: say it again once the window has passed.
			this.#sentState = null;
			this.#deferState(CONTROL_WINDOW_MS);
			this.#d.notice?.(RATE_TEXT, 'error');
			return true;
		}
		// A refused leave: the server still has us in the call. Leave again, unless we re-joined.
		this.#clearLeaveRetry();
		this.#leaveTimer = setTimeout(() => {
			this.#leaveTimer = null;
			if (this.phase === 'idle' && !this.#destroyed && this.#joinId === null)
				this.#control({ t: 'rtc.leave' });
		}, CONTROL_WINDOW_MS);
		return true;
	}

	/** May throw (the browser rejects the configuration): see #linkFailed. */
	#link(peerId: string, initiator: boolean): PeerLink {
		const Peer = this.#d.Peer ?? globalThis.RTCPeerConnection;
		const MediaStreamImpl = this.#d.MediaStreamImpl ?? globalThis.MediaStream;
		const link = new PeerLink({
			peerId,
			selfId: this.selfId!,
			iceServers: this.#iceServers,
			initiator,
			send: (data) => void this.#d.send({ t: 'rtc.signal', to: peerId, data }),
			tracks: () => ({ audio: this.mic, video: this.cam }),
			videoBitrate: () => videoBitrate(this.links.size),
			onChange: () => this.#emit(),
			Peer,
			MediaStreamImpl,
			restartDelayMs: this.#d.restartDelayMs,
			connectTimeoutMs: this.#d.connectTimeoutMs,
			log: this.#d.log
		});
		this.links.set(peerId, link);
		if (!initiator) this.#applyBitrates();
		return link;
	}

	#dropLink(peerId: string) {
		const link = this.links.get(peerId);
		if (!link) return;
		link.close();
		this.links.delete(peerId);
		this.#applyBitrates();
	}

	#closeLinks() {
		for (const l of this.links.values()) l.close();
		this.links.clear();
	}

	#applyBitrates() {
		for (const l of this.links.values()) l.applyBitrate();
	}

	async #pushTracks() {
		await Promise.all([...this.links.values()].map((l) => l.updateTracks()));
	}

	#end(reason: RtcLeftReason | null) {
		// Every capture still on its way now belongs to an ended attempt.
		this.#session++;
		this.#want = { mic: false, camera: false };
		this.#inflight = { mic: null, camera: null };
		if (this.#stateTimer) clearTimeout(this.#stateTimer);
		this.#stateTimer = null;
		this.#closeLinks();
		this.#stopLocal();
		this.selfId = null;
		this.#joinId = null;
		this.phase = 'idle';
		this.audio = false;
		this.video = false;
		this.error = reason === 'full' ? 'full' : reason === 'forbidden' ? 'forbidden' : null;
		this.errorDetail = null;
		if (reason) this.#d.notice?.(LEFT_TEXT[reason], reason === 'moved' ? 'info' : 'error');
		this.#emit();
	}

	#stopLocal() {
		this.#install('mic', null);
		this.#install('camera', null);
	}

	/** Whether the attempt `session` is over (left, ended, destroyed). */
	#stale(session: number): boolean {
		return this.#destroyed || session !== this.#session || !this.active;
	}

	/**
	 * The gate every captured track passes: true when it may be used, otherwise it is stopped.
	 * `gen` is the capture request of that kind; a newer request supersedes it.
	 */
	#admit(
		kind: Kind,
		track: MediaStreamTrack,
		session: number,
		gen: number,
		wanted: () => boolean
	): boolean {
		if (this.#stale(session) || gen !== this.#gen[kind] || !wanted()) {
			track.onended = null;
			track.stop();
			return false;
		}
		return true;
	}

	/** Captures one track of `kind` through #admit: null when it is no longer wanted. */
	async #acquire(
		kind: Kind,
		get: () => Promise<MediaStreamTrack>,
		wanted: () => boolean
	): Promise<MediaStreamTrack | null> {
		const session = this.#session;
		const gen = ++this.#gen[kind];
		const track = await get();
		return this.#admit(kind, track, session, gen, wanted) ? track : null;
	}

	/** Marks `p` as the capture of `kind` in flight until it settles. */
	#busy(kind: Kind, p: Promise<void>) {
		this.#inflight[kind] = p;
		void p.then(() => {
			if (this.#inflight[kind] === p) {
				this.#inflight[kind] = null;
				this.#emit();
			}
		});
	}

	/** Captures `kind` (or joins the capture in flight) for a toggle. Never rejects. */
	#ensure(kind: Kind): Promise<void> {
		const busy = this.#inflight[kind];
		if (busy) return busy;
		const session = this.#session;
		const run = (async () => {
			try {
				const track = await this.#acquire(
					kind,
					() => this.#capture(kind),
					() => this.#want[kind]
				);
				if (track) this.#install(kind, track);
			} catch (e) {
				if (this.#stale(session) || !this.#want[kind]) return;
				this.#want[kind] = false;
				this.#d.notice?.(kind === 'mic' ? micError(e) : cameraError(e), 'error');
			}
		})();
		this.#busy(kind, run);
		this.#emit();
		return run;
	}

	/** Makes `t` the track of `kind`; the one it replaces is stopped. */
	#install(kind: Kind, t: MediaStreamTrack | null) {
		const old = kind === 'mic' ? this.mic : this.cam;
		if (old && old !== t) {
			old.onended = null;
			old.stop();
		}
		if (kind === 'mic') {
			this.mic = t;
			if (t) t.enabled = this.#want.mic;
		} else {
			this.cam = t;
			const MS = this.#d.MediaStreamImpl ?? globalThis.MediaStream;
			if (old !== t) this.preview = t && MS ? new MS([t]) : null;
		}
		if (t) t.onended = () => void this.#deviceLost(kind);
	}

	/** Puts what is wanted on the wire: track state, senders, `rtc.state`. */
	async #applyLocal() {
		const session = this.#session;
		if (this.mic) this.mic.enabled = this.#want.mic;
		this.audio = this.#want.mic && !!this.mic;
		this.video = !!this.cam;
		await this.#pushTracks();
		if (this.#stale(session)) return;
		this.#sendState();
		this.#emit();
	}

	async #getUserMedia(c: MediaStreamConstraints): Promise<MediaStream> {
		const md = this.#mediaDevices();
		if (!md?.getUserMedia)
			throw Object.assign(new Error('no mediaDevices'), { name: 'NotFoundError' });
		return md.getUserMedia(c);
	}

	/** One track of `kind`; a remembered device that is gone falls back to the default. */
	async #capture(kind: 'mic' | 'camera', id = this.prefs.device(kind)): Promise<MediaStreamTrack> {
		const constraints = (dev: string | null): MediaStreamConstraints =>
			kind === 'mic' ? { audio: audioConstraints(dev) } : { video: videoConstraints(dev) };
		let stream: MediaStream;
		try {
			stream = await this.#getUserMedia(constraints(id));
		} catch (e) {
			if (!id || mediaErrorKind(e) !== 'nodevice') throw e;
			stream = await this.#getUserMedia(constraints(null));
		}
		const track = kind === 'mic' ? stream.getAudioTracks()[0] : stream.getVideoTracks()[0];
		if (!track) throw Object.assign(new Error('no track'), { name: 'NotFoundError' });
		return track;
	}

	/** Join: one prompt for both when both are on; the camera failing alone isn't fatal. */
	async #captureForJoin(session: number, audio: boolean, video: boolean) {
		const take = (kind: Kind, get: () => Promise<MediaStreamTrack>) =>
			this.#acquire(kind, get, () => this.#want[kind]).then((t) => {
				if (t) this.#install(kind, t);
			});
		if (audio && video) {
			const gens = { mic: ++this.#gen.mic, camera: ++this.#gen.camera };
			let stream: MediaStream | null = null;
			try {
				stream = await this.#getUserMedia({
					audio: audioConstraints(this.prefs.device('mic')),
					video: videoConstraints(this.prefs.device('camera'))
				});
			} catch (e) {
				if (mediaErrorKind(e) === 'denied') throw e;
				// A remembered device that is gone, or the camera busy / missing: retry apart.
			}
			if (stream) {
				const [a, ...moreA] = stream.getAudioTracks();
				const [v, ...moreV] = stream.getVideoTracks();
				for (const t of [...moreA, ...moreV]) t.stop();
				const want = (kind: Kind) => () => this.#want[kind];
				if (a && this.#admit('mic', a, session, gens.mic, want('mic'))) this.#install('mic', a);
				if (v && this.#admit('camera', v, session, gens.camera, want('camera')))
					this.#install('camera', v);
				return;
			}
			if (this.#stale(session)) return;
			await take('mic', () => this.#capture('mic'));
			if (this.#stale(session)) return;
			try {
				await take('camera', () => this.#capture('camera'));
			} catch (e) {
				if (!this.#stale(session))
					this.#d.notice?.(`${cameraError(e)} Joined with the microphone only.`, 'error');
			}
		} else if (audio) {
			await take('mic', () => this.#capture('mic'));
		} else if (video) {
			await take('camera', () => this.#capture('camera'));
		}
	}

	#onDeviceChange = () => void this.refreshDevices();

	#watchDevices() {
		if (this.#watchingDevices) return;
		const md = this.#mediaDevices();
		if (!md?.addEventListener) return;
		md.addEventListener('devicechange', this.#onDeviceChange);
		this.#watchingDevices = true;
	}

	/** A device in use went away: switch to the default one, or turn it off. */
	async #deviceLost(kind: Kind) {
		const old = kind === 'mic' ? this.mic : this.cam;
		if (!this.active || !old || this.#inflight[kind]) return;
		const session = this.#session;
		old.onended = null;
		old.stop();
		this.prefs.setDevice(kind, null);
		const still = () => (kind === 'mic' ? this.mic === old : this.cam === old);
		const run = (async () => {
			try {
				const track = await this.#acquire(kind, () => this.#capture(kind, null), still);
				if (!track) return;
				this.#install(kind, track);
				this.#d.notice?.(LOST_TEXT[kind][0], 'info');
			} catch {
				if (this.#stale(session) || !still()) return;
				this.#want[kind] = false;
				this.#install(kind, null);
				this.#d.notice?.(LOST_TEXT[kind][1], 'error');
			}
		})();
		this.#busy(kind, run);
		await run;
		if (!this.#stale(session)) await this.#applyLocal();
	}
}

function stateKey(audio: boolean, video: boolean) {
	return `${audio ? 1 : 0}${video ? 1 : 0}`;
}

function micError(e: unknown): string {
	switch (mediaErrorKind(e)) {
		case 'denied':
			return 'Microphone access is blocked. Allow it in the site settings, then try again.';
		case 'nodevice':
			return 'No microphone found.';
		case 'busy':
			return 'Your microphone is in use by another app.';
		default:
			return 'Couldn’t start the microphone.';
	}
}

function cameraError(e: unknown): string {
	switch (mediaErrorKind(e)) {
		case 'denied':
			return 'Camera access is blocked. Allow it in the site settings, then try again.';
		case 'nodevice':
			return 'No camera found.';
		case 'busy':
			return 'Your camera is in use by another app.';
		default:
			return 'Couldn’t start the camera.';
	}
}
