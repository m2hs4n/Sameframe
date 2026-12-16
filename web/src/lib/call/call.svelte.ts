/**
 * Reactive face of the call engine for the room UI. The engine does the work; this mirrors
 * its state into runes after every change and owns the browser-only parts: remote audio
 * playback (independent of any tile, retried after an autoplay refusal), speaking detection
 * and `pagehide`.
 */
import type { RtcPeer, ServerMessage } from '../api/types';
import { RemoteAudio, sinkSupported } from './audio';
import {
	CallEngine,
	type CallCommand,
	type CallEngineDeps,
	type CallPhase,
	type DeviceOption
} from './engine';
import type { CallErrorKind } from './media';
import type { LinkState } from './peer';
import { CallPrefs, type DeviceKind, type PersonPref } from './prefs';
import { SpeakingMeter } from './speaking';

export type CallStoreOptions = {
	send: (cmd: CallCommand) => number | null;
	notice: (message: string, tone: 'error' | 'info') => void;
	/** Our user id (from the room's hello). */
	selfUserId: () => string | null;
} & Omit<CallEngineDeps, 'send' | 'notice'>;

const isBrowser = typeof window !== 'undefined' && typeof document !== 'undefined';

export class CallStore {
	readonly engine: CallEngine;

	phase = $state<CallPhase>('idle');
	error = $state<CallErrorKind | null>(null);
	/** A more specific explanation of `error`, when there is one. */
	errorDetail = $state<string | null>(null);
	/** A microphone / camera capture is on its way (permission prompt open). */
	pending = $state({ mic: false, camera: false });
	/** What the toggles show in the call: asked for last (on while its prompt is open). */
	wanted = $state({ mic: false, camera: false });
	/** The browser refused to play someone's voice until the user interacts with the page. */
	audioBlocked = $state(false);
	/** The room's call roster (join order), us included. */
	peers = $state.raw<RtcPeer[]>([]);
	max = $state(8);
	selfPeerId = $state<string | null>(null);
	/** Our microphone / camera (in the call). */
	audio = $state(false);
	video = $state(false);
	preview = $state.raw<MediaStream | null>(null);
	links = $state.raw<Record<string, { state: LinkState; stream: MediaStream }>>({});
	/** User ids speaking right now (replaced, never mutated). */
	// eslint-disable-next-line svelte/prefer-svelte-reactivity
	speaking = $state.raw<ReadonlySet<string>>(new Set());
	devices = $state.raw<Record<DeviceKind, DeviceOption[]>>({ mic: [], camera: [], speaker: [] });
	chosen = $state<Record<DeviceKind, string | null>>({ mic: null, camera: null, speaker: null });
	/** Pre-join toggles (how to enter the call). */
	joinWith = $state({ audio: true, video: false });
	/** Call volume (separate from the film's volume). */
	volume = $state(1);
	people = $state.raw<Record<string, PersonPref>>({});

	readonly supported: boolean;
	readonly canPickSpeaker: boolean;

	#o: CallStoreOptions;
	#prefs: CallPrefs;
	#audio: RemoteAudio | null = null;
	#meter: SpeakingMeter | null = null;

	constructor(o: CallStoreOptions) {
		this.#o = o;
		this.#prefs = o.prefs ?? new CallPrefs();
		this.engine = new CallEngine({ ...o, prefs: this.#prefs });
		this.supported = this.engine.supported;
		this.canPickSpeaker = isBrowser && sinkSupported();
		this.joinWith = { ...this.#prefs.data.join };
		this.volume = this.#prefs.data.volume;
		this.people = { ...this.#prefs.data.people };
		this.#syncChosen();
		this.engine.onChange(() => this.#sync());
		if (isBrowser) window.addEventListener('pagehide', this.#onPageHide);
	}

	/* ---- derived -------------------------------------------------------------------- */

	/** In the call, or on the way in / back in. */
	get active() {
		return this.phase !== 'idle';
	}

	get inCall() {
		return this.phase === 'in';
	}

	/** People in the room's call right now. */
	get count() {
		return this.peers.length;
	}

	get full() {
		return !this.active && this.peers.length >= this.max;
	}

	person(userId: string): PersonPref {
		return this.people[userId] ?? { volume: 1, muted: false };
	}

	/* ---- actions -------------------------------------------------------------------- */

	handle(m: ServerMessage): boolean {
		return this.engine.handle(m);
	}

	connectionChanged(s: Parameters<CallEngine['connectionChanged']>[0]) {
		this.engine.connectionChanged(s);
	}

	setJoinWith(patch: Partial<{ audio: boolean; video: boolean }>) {
		this.joinWith = { ...this.joinWith, ...patch };
		this.#prefs.setJoin(this.joinWith);
	}

	async join() {
		this.#ensureOutputs();
		this.#audio?.resume();
		await this.engine.join(this.joinWith);
	}

	leave() {
		this.engine.leave();
	}

	/* Toggles flip what was asked for last, so a click while the prompt is open cancels it. */
	toggleMic() {
		void this.engine.setMic(!this.engine.wants('mic'));
	}

	toggleCamera() {
		void this.engine.setCamera(!this.engine.wants('camera'));
	}

	/** "Tap to hear the call": retries playback from this gesture. */
	resumeAudio() {
		this.#audio?.resume();
	}

	retry(peerId: string) {
		this.engine.retry(peerId);
	}

	clearError() {
		this.engine.error = null;
		this.engine.errorDetail = null;
		this.error = null;
		this.errorDetail = null;
	}

	refreshDevices() {
		void this.engine.refreshDevices();
	}

	selectDevice(kind: DeviceKind, id: string | null) {
		void this.engine.selectDevice(kind, id).then(() => {
			if (kind === 'speaker') this.#audio?.setSink(id);
		});
	}

	setVolume(v: number) {
		this.#prefs.setVolume(v);
		this.volume = this.#prefs.data.volume;
		this.#syncAudio();
	}

	setPerson(userId: string, p: Partial<PersonPref>) {
		this.#prefs.setPerson(userId, p);
		this.people = { ...this.#prefs.data.people };
		this.#syncAudio();
	}

	destroy() {
		if (isBrowser) window.removeEventListener('pagehide', this.#onPageHide);
		this.engine.destroy();
		this.#audio?.clear();
		this.#audio = null;
		this.audioBlocked = false;
		this.#meter?.destroy();
		this.#meter = null;
	}

	/* ---- internals ------------------------------------------------------------------ */

	#onPageHide = () => this.engine.leave();

	#ensureOutputs() {
		if (!isBrowser) return;
		if (!this.#audio) {
			this.#audio = new RemoteAudio({ onBlocked: (b) => (this.audioBlocked = b) });
			this.#audio.setSink(this.#prefs.device('speaker'));
		}
		if (!this.#meter && (globalThis.AudioContext || 'webkitAudioContext' in globalThis)) {
			this.#meter = new SpeakingMeter((s) => (this.speaking = s));
		}
	}

	#sync() {
		const e = this.engine;
		this.phase = e.phase;
		this.error = e.error;
		this.errorDetail = e.errorDetail;
		const pending = { mic: e.pending('mic'), camera: e.pending('camera') };
		if (pending.mic !== this.pending.mic || pending.camera !== this.pending.camera)
			this.pending = pending;
		// Muted mic = off; a camera still on its way = on.
		const wanted = {
			mic: e.audio || (pending.mic && e.wants('mic')),
			camera: e.video || (pending.camera && e.wants('camera'))
		};
		if (wanted.mic !== this.wanted.mic || wanted.camera !== this.wanted.camera)
			this.wanted = wanted;
		this.peers = [...e.roster.values()];
		this.max = e.max;
		this.selfPeerId = e.selfId;
		this.audio = e.audio;
		this.video = e.video;
		this.preview = e.preview;
		const links: Record<string, { state: LinkState; stream: MediaStream }> = {};
		for (const [id, l] of e.links) links[id] = { state: l.state, stream: l.stream };
		this.links = links;
		this.devices = e.devices;
		this.#syncChosen();
		this.#syncAudio();
		this.#syncMeter();
	}

	#syncChosen() {
		const present = (kind: DeviceKind) => {
			const id = this.#prefs.device(kind);
			const list = this.engine.devices[kind];
			return id && (!list.length || list.some((d) => d.id === id)) ? id : null;
		};
		this.chosen = { mic: present('mic'), camera: present('camera'), speaker: present('speaker') };
	}

	#userOf(peerId: string) {
		return this.engine.roster.get(peerId)?.user.id ?? null;
	}

	#syncAudio() {
		if (!this.#audio) return;
		const entries = [];
		for (const [peerId, l] of this.engine.links) {
			const userId = this.#userOf(peerId);
			if (userId) entries.push({ peerId, userId, stream: l.stream });
		}
		this.#audio.sync(entries, (userId) => {
			const p = this.person(userId);
			return p.muted ? 0 : this.volume * p.volume;
		});
	}

	#syncMeter() {
		if (!this.#meter) return;
		// eslint-disable-next-line svelte/prefer-svelte-reactivity
		const tracks = new Map<string, MediaStreamTrack>();
		const self = this.#o.selfUserId();
		if (self && this.engine.mic && this.engine.phase === 'in') tracks.set(self, this.engine.mic);
		for (const [peerId, l] of this.engine.links) {
			const userId = this.#userOf(peerId);
			const track = l.stream.getAudioTracks()[0];
			if (userId && track && l.state === 'connected') tracks.set(userId, track);
		}
		this.#meter.sync(tracks);
	}
}
