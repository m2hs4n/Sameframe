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
	log?: (msg: string, e?: unknown) => void;
};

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
	#joinId: number | null = null;
	#iceServers: RTCIceServer[] = [];
	#listeners = new Set<() => void>();
	#destroyed = false;
	#watchingDevices = false;
	#recovering = new Set<'mic' | 'camera'>();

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
		this.error = null;
		this.audio = want.audio;
		this.video = want.video;
		this.phase = want.audio || want.video ? 'asking' : 'joining';
		this.#emit();
		if (want.audio || want.video) {
			try {
				await this.#captureForJoin(want.audio, want.video);
			} catch (e) {
				if (this.phase === 'asking') {
					this.phase = 'idle';
					this.error = mediaErrorKind(e);
					this.#stopLocal();
					this.#emit();
				}
				return;
			}
			// Left (or destroyed) while the prompt was open.
			if (this.phase !== 'asking') {
				this.#stopLocal();
				return;
			}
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
		if (this.phase === 'in' || this.phase === 'joining') this.#d.send({ t: 'rtc.leave' });
		this.#end(null);
	}

	async setMic(on: boolean): Promise<void> {
		if (!this.active) return;
		if (on && !this.mic) {
			try {
				this.#setMicTrack(await this.#capture('mic'));
			} catch (e) {
				this.#d.notice?.(micError(e), 'error');
				return;
			}
		}
		if (this.mic) this.mic.enabled = on;
		this.audio = on && !!this.mic;
		await this.#pushTracks();
		this.#sendState();
		this.#emit();
	}

	async setCamera(on: boolean): Promise<void> {
		if (!this.active) return;
		if (on && !this.cam) {
			try {
				this.#setCamTrack(await this.#capture('camera'));
			} catch (e) {
				this.#d.notice?.(cameraError(e), 'error');
				return;
			}
		} else if (!on && this.cam) {
			this.cam.stop();
			this.#setCamTrack(null);
		}
		this.video = !!this.cam;
		await this.#pushTracks();
		this.#sendState();
		this.#emit();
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
		const current = kind === 'mic' ? this.mic : this.cam;
		if (!current || !this.active) return;
		try {
			const track = await this.#capture(kind, id);
			if (kind === 'mic') {
				track.enabled = current.enabled;
				this.#setMicTrack(track);
			} else this.#setCamTrack(track);
			current.stop();
			await this.#pushTracks();
		} catch (e) {
			this.#d.notice?.(kind === 'mic' ? micError(e) : cameraError(e), 'error');
		}
		this.#emit();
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
				if (this.phase === 'reconnecting' || this.phase === 'in' || this.phase === 'joining') {
					// A new socket: our old session ended with the old one. Join again.
					this.#closeLinks();
					this.selfId = null;
					this.phase = 'joining';
					this.#sendJoin();
				}
				this.#emit();
				return false;
			case 'rtc.joined':
				this.#onJoined(m.self, m.peers, m.iceServers);
				return true;
			case 'rtc.peer':
				this.roster.set(m.peer.peerId, m.peer);
				this.#emit();
				return true;
			case 'rtc.peer.gone':
				this.roster.delete(m.peerId);
				if (m.peerId === this.selfId && this.phase === 'in') {
					// Our session ended on the server without an rtc.left (e.g. re-joined).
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
		if (this.phase === 'in' || this.phase === 'joining') {
			this.#closeLinks();
			this.selfId = null;
			this.#joinId = null;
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

	#sendJoin() {
		const id = this.#d.send({ t: 'rtc.join', audio: this.audio, video: this.video });
		if (id === null) {
			// Not connected: the next hello joins.
			this.#joinId = null;
			this.phase = 'reconnecting';
		} else {
			this.#joinId = id;
		}
	}

	#sendState() {
		if (this.phase === 'in') this.#d.send({ t: 'rtc.state', audio: this.audio, video: this.video });
	}

	#onJoined(self: string, peers: RtcPeer[], iceServers: IceServer[]) {
		if (this.phase !== 'joining') {
			// We left while the join was in flight: end that session too.
			if (this.phase === 'idle') this.#d.send({ t: 'rtc.leave' });
			return;
		}
		this.selfId = self;
		this.#joinId = null;
		this.#iceServers = iceServers.map((s) => ({ ...s }));
		this.phase = 'in';
		for (const p of peers) this.roster.set(p.peerId, p);
		for (const p of peers) if (p.peerId !== self) this.#link(p.peerId, true);
		this.#applyBitrates();
		this.#emit();
	}

	#onSignal(from: string, data: RtcSignalData) {
		// Only participants the server lists, and only while we are in the call.
		if (this.phase !== 'in' || !this.selfId || from === this.selfId) return;
		if (!this.roster.has(from) || !data || typeof data !== 'object') return;
		const link = this.links.get(from) ?? this.#link(from, false);
		void link.signal(data);
	}

	#onError(m: ErrorMessage): boolean {
		if (m.re == null || m.re !== this.#joinId) return false;
		this.#joinId = null;
		if (m.code === 'forbidden') {
			this.#end(null);
			this.error = 'forbidden';
			this.#emit();
			return true;
		}
		this.#end(null);
		this.error = 'failed';
		this.#emit();
		return false;
	}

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
		this.#closeLinks();
		this.#stopLocal();
		this.selfId = null;
		this.#joinId = null;
		this.phase = 'idle';
		this.audio = false;
		this.video = false;
		this.error = reason === 'full' ? 'full' : reason === 'forbidden' ? 'forbidden' : null;
		if (reason) this.#d.notice?.(LEFT_TEXT[reason], reason === 'moved' ? 'info' : 'error');
		this.#emit();
	}

	#stopLocal() {
		for (const t of [this.mic, this.cam]) {
			if (!t) continue;
			t.onended = null;
			t.stop();
		}
		this.mic = null;
		this.#setCamTrack(null);
	}

	#setMicTrack(t: MediaStreamTrack | null) {
		if (this.mic) this.mic.onended = null;
		this.mic = t;
		if (t) t.onended = () => void this.#deviceLost('mic');
	}

	#setCamTrack(t: MediaStreamTrack | null) {
		if (this.cam) this.cam.onended = null;
		this.cam = t;
		if (t) t.onended = () => void this.#deviceLost('camera');
		const MS = this.#d.MediaStreamImpl ?? globalThis.MediaStream;
		this.preview = t && MS ? new MS([t]) : null;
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
	async #captureForJoin(audio: boolean, video: boolean) {
		if (audio && video) {
			const mic = this.prefs.device('mic');
			const camera = this.prefs.device('camera');
			let stream: MediaStream | null = null;
			try {
				stream = await this.#getUserMedia({
					audio: audioConstraints(mic),
					video: videoConstraints(camera)
				});
			} catch (e) {
				const kind = mediaErrorKind(e);
				if (kind === 'denied') throw e;
				// A remembered device that is gone, or the camera busy / missing: retry apart.
			}
			if (stream) {
				this.#setMicTrack(stream.getAudioTracks()[0] ?? null);
				this.#setCamTrack(stream.getVideoTracks()[0] ?? null);
			} else {
				this.#setMicTrack(await this.#capture('mic'));
				try {
					this.#setCamTrack(await this.#capture('camera'));
				} catch (e) {
					this.#d.notice?.(`${cameraError(e)} Joined with the microphone only.`, 'error');
				}
			}
		} else if (audio) {
			this.#setMicTrack(await this.#capture('mic'));
		} else if (video) {
			this.#setCamTrack(await this.#capture('camera'));
		}
		this.audio = audio && !!this.mic;
		this.video = !!this.cam;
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
	async #deviceLost(kind: 'mic' | 'camera') {
		if (!this.active || this.#recovering.has(kind)) return;
		const old = kind === 'mic' ? this.mic : this.cam;
		if (!old) return;
		this.#recovering.add(kind);
		try {
			old.onended = null;
			old.stop();
			this.prefs.setDevice(kind, null);
			try {
				const track = await this.#capture(kind, null);
				if (!this.active) {
					track.stop();
					return;
				}
				if (kind === 'mic') {
					track.enabled = old.enabled;
					this.#setMicTrack(track);
				} else this.#setCamTrack(track);
				this.#d.notice?.(LOST_TEXT[kind][0], 'info');
			} catch {
				if (kind === 'mic') {
					this.#setMicTrack(null);
					this.audio = false;
				} else {
					this.#setCamTrack(null);
					this.video = false;
				}
				this.#d.notice?.(LOST_TEXT[kind][1], 'error');
				this.#sendState();
			}
			await this.#pushTracks();
			this.#emit();
		} finally {
			this.#recovering.delete(kind);
		}
	}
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
