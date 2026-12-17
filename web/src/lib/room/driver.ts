/**
 * Sync driver: runs the pure engine (`sync.ts`) against a player adapter every 500 ms and
 * immediately on playback messages / player events, executes the resulting action, and owns
 * the autoplay-policy fallback (DESIGN §6.4: retry muted, then ask the viewer to join).
 */
import type { Playback } from '../api/types';
import type { PlayerAdapter } from '../player/adapter';
import { localNow } from './clock';
import {
	decide,
	initialMemory,
	INITIAL_SEEK_LEAD_HTML5,
	type EngineMemory,
	type SyncDecision
} from './sync';

export const TICK_MS = 500;

/**
 * - `ok`: playing normally (or not needed yet)
 * - `muted`: the browser only allowed muted playback → "Tap to unmute"
 * - `blocked`: even muted playback was refused → "Join playback"
 */
export type AutoplayState = 'ok' | 'muted' | 'blocked';

export type DriverOptions = {
	adapter: PlayerAdapter;
	getPlayback: () => Playback;
	serverNow: () => number;
	onDecision?: (d: SyncDecision) => void;
	onAutoplay?: (state: AutoplayState) => void;
};

export class SyncDriver {
	#o: DriverOptions;
	#memory: EngineMemory;
	#interval: ReturnType<typeof setInterval> | null = null;
	#wake: ReturnType<typeof setTimeout> | null = null;
	#kickQueued = false;
	#playPending = false;
	#autoplay: AutoplayState = 'ok';
	#stopped = true;
	#offs: (() => void)[] = [];

	constructor(o: DriverOptions) {
		this.#o = o;
		this.#memory = this.#fresh();
	}

	#fresh() {
		return initialMemory(this.#o.adapter.capabilities.fineRate ? INITIAL_SEEK_LEAD_HTML5 : 0);
	}

	get autoplay() {
		return this.#autoplay;
	}

	start() {
		if (!this.#stopped) return;
		this.#stopped = false;
		const a = this.#o.adapter;
		this.#offs.push(a.on('change', this.kick), a.on('ready', this.kick));
		this.#interval = setInterval(() => this.#tick(), TICK_MS);
		this.kick();
	}

	stop() {
		this.#stopped = true;
		if (this.#interval) clearInterval(this.#interval);
		if (this.#wake) clearTimeout(this.#wake);
		this.#interval = this.#wake = null;
		for (const off of this.#offs) off();
		this.#offs = [];
	}

	/**
	 * Check the player's offset on its next steady tick and correct it with one seek if it is
	 * off (after a refused or deduplicated intent from YouTube's own controls).
	 */
	recheck() {
		this.#memory = { ...this.#memory, startCheck: true };
		this.kick();
	}

	/** New media: forget seek history. */
	resetMemory() {
		this.#memory = this.#fresh();
	}

	/** Run the engine as soon as possible (coalesced). */
	kick = () => {
		if (this.#stopped || this.#kickQueued) return;
		this.#kickQueued = true;
		queueMicrotask(() => {
			this.#kickQueued = false;
			this.#tick();
		});
	};

	/**
	 * Called from a user gesture ("Tap to unmute" / "Join playback"): the browser now allows
	 * audible playback.
	 */
	async userActivate(): Promise<void> {
		const a = this.#o.adapter;
		a.setMuted(false);
		this.#setAutoplay('ok');
		const pb = this.#o.getPlayback();
		if (pb.playing) {
			// The element sat paused while blocked: catch up with one seek, then play.
			const d = this.#decide();
			if (d.action.type === 'play' && d.action.seekTo != null) {
				this.#memory = d.memory;
				a.seek(d.action.seekTo);
			}
			const r = await a.play();
			if (r === 'blocked') {
				a.setMuted(true);
				const r2 = await a.play();
				this.#setAutoplay(r2 === 'ok' ? 'muted' : 'blocked');
			}
		}
		this.kick();
	}

	#setAutoplay(s: AutoplayState) {
		if (this.#autoplay === s) return;
		this.#autoplay = s;
		this.#o.onAutoplay?.(s);
	}

	#decide(): SyncDecision {
		const a = this.#o.adapter;
		return decide({
			playback: this.#o.getPlayback(),
			serverNow: this.#o.serverNow(),
			now: localNow(),
			player: a.snapshot(),
			capabilities: a.capabilities,
			memory: this.#memory
		});
	}

	#tick() {
		if (this.#stopped) return;
		// YouTube's arbiter is deciding what the viewer did: don't race it (it kicks when done).
		if (this.#o.adapter.held?.()) return;
		const d = this.#decide();
		// Autoplay blocked: the element stays paused until the viewer taps "Join playback".
		// Don't hard-seek it every tick meanwhile; userActivate() seeks once.
		if (!(this.#autoplay === 'blocked' && d.action.type === 'play')) {
			this.#memory = d.memory;
			this.#execute(d);
		}
		this.#o.onDecision?.(d);
	}

	#execute(d: SyncDecision) {
		const a = this.#o.adapter;
		const act = d.action;
		if (act.type !== 'hold' && this.#wake) {
			clearTimeout(this.#wake);
			this.#wake = null;
		}
		switch (act.type) {
			case 'none':
				return;
			case 'pause':
				a.pause();
				if (act.seekTo != null) a.seek(act.seekTo);
				return;
			case 'seek':
				a.seek(act.to);
				if (act.rate != null) a.setRate(act.rate);
				return;
			case 'setRate':
				a.setRate(act.rate);
				return;
			case 'hold':
				if (act.pause) a.pause();
				if (act.seekTo != null) a.seek(act.seekTo);
				if (this.#wake) clearTimeout(this.#wake);
				// Wake exactly when the shared clock reaches 0 (the 500 ms tick is too coarse).
				this.#wake = setTimeout(() => {
					this.#wake = null;
					this.#tick();
				}, act.wakeInMs);
				return;
			case 'play':
				if (act.seekTo != null) a.seek(act.seekTo);
				a.setRate(act.rate);
				if (this.#playPending) return;
				this.#playPending = true;
				void this.#play().finally(() => {
					this.#playPending = false;
				});
				return;
		}
	}

	async #play() {
		const a = this.#o.adapter;
		const r = await a.play();
		if (r !== 'blocked' || this.#stopped) return;
		// Autoplay policy: retry muted, then give up until the viewer taps.
		a.setMuted(true);
		const r2 = await a.play();
		if (this.#stopped) return;
		this.#setAutoplay(r2 === 'ok' ? 'muted' : 'blocked');
		this.kick();
	}
}
