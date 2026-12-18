/**
 * The YouTube arbiter (ARCHITECTURE §5.4): the one piece of code between the YouTube embed and
 * the sync engine. It issues every command to the player and, with YouTube's own controls on,
 * is the only source of YouTube user intent. Framework-free and clock-injected, so it is tested
 * with a fake player and fake timers (`arbiter.spec.ts`, fixtures recorded from the real embed).
 *
 * - Everything Sameframe asks of the player (play, pause, seek, rate) is recorded as an expected
 *   transition with a timeout. A state change that matches an expectation is ours, never intent.
 * - An unexpected PAUSED while the room plays opens a decision window during which engine
 *   commands for this player are held (`held()`), so the engine cannot undo a pause before it is
 *   recognised. Paused for DECISION_MS without interruption → pause; back to playing at the same
 *   spot → nothing (paused and resumed); somewhere more than JUMP_S away → seek.
 * - An unexpected jump of more than JUMP_S while the room plays (seek bar, keys) is a seek. It is
 *   sent once the embed plays again, from where it actually plays (at most SEEK_DECISION_MAX_MS
 *   later): sent at once, the room clock would run while this embed still loads the new spot and
 *   the viewer who seeked would have to chase the room. Engine commands are held meanwhile.
 * - An unexpected PLAYING while the room is paused → play; a jump while paused → seek (at once);
 *   an unexpected rate change → rate.
 * - Never intent: buffering, anything before the player first settled in the room's state after a
 *   load, anything while a seek / play / pause of ours is pending, ENDED, a hidden tab (and a
 *   moment after it shows again).
 *
 * What the real embed does (recorded with real input, Dec 2026): a click on the picture or the
 * play button reports PAUSED at once; resuming always passes through BUFFERING (~250 ms). A seek
 * by key while playing reports PAUSED *already at the new time*, then BUFFERING, sometimes PAUSED
 * a second time (≤ 60 ms) before PLAYING. A click or drag on the seek bar while playing reports
 * one BUFFERING at the new time (nothing while dragging). Seeking while paused reports no state
 * at all: only `getCurrentTime()` moves. Speed changes fire `onPlaybackRateChange` only; quality
 * changes rebuffer (BUFFERING → PLAYING, no jump). `seekTo` on a cued video starts playback.
 */

export type YTState = -1 | 0 | 1 | 2 | 3 | 5;

export const YT_STATE = {
	UNSTARTED: -1,
	ENDED: 0,
	PLAYING: 1,
	PAUSED: 2,
	BUFFERING: 3,
	CUED: 5
} as const;

const S = YT_STATE;

/** The part of the IFrame API player the arbiter drives and reads. */
export interface ArbiterPlayer {
	playVideo(): void;
	pauseVideo(): void;
	seekTo(seconds: number, allowSeekAhead: boolean): void;
	setPlaybackRate(rate: number): void;
	getPlayerState(): YTState;
	getCurrentTime(): number;
	getPlaybackRate(): number;
}

/** A user action read from YouTube's own controls. */
export type YouTubeIntent =
	| { type: 'play'; position: number }
	| { type: 'pause'; position: number }
	| { type: 'seek'; position: number }
	| { type: 'rate'; rate: number };

/**
 * Decision window after an unexpected PAUSED. The real embed follows a seek's PAUSED with
 * BUFFERING within 10–60 ms; 350 ms leaves a wide margin and keeps a pause's propagation
 * under half a second. A pause and resume within it is a no-op.
 */
export const DECISION_MS = 350;
/** A window kept open by BUFFERING (a resume still loading) closes without intent after this. */
export const DECISION_MAX_MS = 3000;
/** A seek still loading after this is sent anyway (from where the embed is). */
export const SEEK_DECISION_MAX_MS = 1500;
/** A position change this far from where the player should be is a seek. */
export const JUMP_S = 1.0;
/** Expected pause / rate transitions time out after this. */
export const EXPECT_MS = 2000;
/** Expected PLAYING (our play, or the auto-start of a seek on a cued video) times out after this. */
export const PLAY_EXPECT_MS = 5000;
/** The player must sit in the room's state this long after a load before intent is read. */
export const ARM_MS = 500;
/** After an accepted play / pause intent, engine commands wait until the room agrees, at most this. */
export const INTENT_HOLD_MS = 1000;
/** No intent this soon after the tab became visible again (timers were throttled meanwhile). */
export const VISIBLE_GRACE_MS = 1000;
/** After `seekTo` the API may report the old time for a while: the seek is pending until then. */
export const SEEK_SETTLE_MS = 8000;
export const SEEK_LANDED = 0.5;

export type ArbiterOptions = {
	/** Read intent from the player (YouTube's own controls). Off: commands only. */
	detect: boolean;
	/** The room's (optimistic) play state. */
	roomPlaying: () => boolean;
	/** Sends the intent as a room command; false when it was not (no `control`). */
	onIntent?: (intent: YouTubeIntent) => boolean;
	/** The hold on engine commands ended (or an intent was handled): run the engine now. */
	onRelease?: () => void;
	/** Monotonic ms. */
	now?: () => number;
	hidden?: () => boolean;
};

type Sample = { at: number; s: YTState; t: number; r: number };
/**
 * An open decision: `pause` after an unexpected PAUSED (`from`: where it paused), `seek` after a
 * jump while the room plays. `pausedSince`: the current uninterrupted PAUSED began then.
 */
type Window = { kind: 'pause' | 'seek'; from: number; pausedSince: number | null; max: number };

export class YouTubeArbiter {
	#o: ArbiterOptions;
	#now: () => number;
	#p: ArbiterPlayer | null = null;
	#last: Sample | null = null;
	/** Pending expectations (local ms deadlines). */
	#expPlay: number | null = null;
	#expPause: number | null = null;
	#expRate: { rate: number; until: number } | null = null;
	#seek: { to: number; at: number } | null = null;
	/** What Sameframe last asked for (YouTube reports BUFFERING both while playing and seeking). */
	#want = false;
	#armed = false;
	#armSince: number | null = null;
	#window: Window | null = null;
	#timer: ReturnType<typeof setTimeout> | null = null;
	#hold: { kind: 'play' | 'pause'; until: number } | null = null;
	#graceUntil = 0;
	#inSample = false;

	constructor(o: ArbiterOptions) {
		this.#o = o;
		this.#now = o.now ?? (() => performance.now());
	}

	get detect() {
		return this.#o.detect;
	}

	/** Sameframe wants the player running (for reading BUFFERING). */
	get wantPlaying() {
		return this.#want;
	}

	/** A new player, or a new video cued on it: forget everything. */
	attach(p: ArbiterPlayer | null) {
		this.#p = p;
		this.reset();
	}

	reset() {
		this.#last = null;
		this.#expPlay = this.#expPause = null;
		this.#expRate = null;
		this.#seek = null;
		this.#want = false;
		this.#armed = false;
		this.#armSince = null;
		this.#hold = null;
		this.#closeWindow();
	}

	destroy() {
		this.#closeWindow();
		this.#p = null;
	}

	/* ---- commands (the sync engine, through the adapter) ------------------------------- */

	/** Engine commands are held while a decision is open or an intent is in flight. */
	#blocked(): boolean {
		return this.#o.detect && (!!this.#window || !!this.#hold);
	}

	play(): boolean {
		const p = this.#p;
		if (!p || this.#blocked()) return false;
		this.#want = true;
		this.#expPlay = this.#now() + PLAY_EXPECT_MS;
		p.playVideo();
		return true;
	}

	pause() {
		const p = this.#p;
		if (!p || this.#blocked()) return;
		this.#want = false;
		const s = p.getPlayerState();
		if (s === S.PAUSED || s === S.CUED || s === S.UNSTARTED || s === S.ENDED) return;
		this.#expPause = this.#now() + EXPECT_MS;
		p.pauseVideo();
	}

	seek(seconds: number) {
		const p = this.#p;
		if (!p || this.#blocked()) return;
		const to = Math.max(0, seconds);
		const pending = this.pendingSeek();
		// The same seek again (the engine re-checking before the embed caught up): let it land.
		if (pending && Math.abs(pending.to - to) < 0.3) return;
		const now = this.#now();
		this.#seek = { to, at: now };
		// `seekTo` on a cued / unstarted / ended video starts playback by itself.
		const s = p.getPlayerState();
		if (s === S.CUED || s === S.UNSTARTED || s === S.ENDED) this.#expPlay = now + PLAY_EXPECT_MS;
		p.seekTo(to, true);
	}

	setRate(rate: number) {
		const p = this.#p;
		if (!p || this.#blocked()) return;
		if (p.getPlaybackRate() === rate) return;
		this.#expRate = { rate, until: this.#now() + EXPECT_MS };
		p.setPlaybackRate(rate);
	}

	/** Our last seek, while the API still reports a time away from it. */
	pendingSeek(): { to: number; at: number } | null {
		const ps = this.#seek;
		if (!ps || !this.#p) return null;
		const t = this.#p.getCurrentTime() || 0;
		if (Math.abs(t - ps.to) <= SEEK_LANDED || this.#now() - ps.at > SEEK_SETTLE_MS) {
			this.#seek = null;
			return null;
		}
		return ps;
	}

	/**
	 * Whether the engine must leave this player alone right now (a decision is open, or an
	 * accepted intent has not reached the room state yet). Samples the player first, so a pause
	 * the engine is about to see is classified before the engine acts on it.
	 */
	held(): boolean {
		if (!this.#o.detect) return false;
		this.sample();
		if (this.#window) return true;
		const h = this.#hold;
		if (h) {
			const agrees = h.kind === 'play' ? this.#o.roomPlaying() : !this.#o.roomPlaying();
			if (agrees || this.#now() >= h.until) this.#hold = null;
			else return true;
		}
		return false;
	}

	/* ---- observation -------------------------------------------------------------------- */

	/**
	 * Reads the player and classifies what changed since the last sample. Called on every
	 * state / rate event, by the adapter's fast poll, and before every engine decision.
	 */
	sample() {
		if (this.#inSample) return;
		this.#inSample = true;
		try {
			this.#sample();
		} finally {
			this.#inSample = false;
		}
	}

	#sample() {
		const p = this.#p;
		if (!p) return;
		const now = this.#now();
		let s: YTState, t: number, r: number;
		try {
			s = p.getPlayerState();
			t = p.getCurrentTime() || 0;
			r = p.getPlaybackRate() || 1;
		} catch {
			return;
		}
		const prev = this.#last;
		this.#last = { at: now, s, t, r };

		// Expectations: met (this sample is then ours as well), or timed out.
		const ours = !!this.#seek || this.#expPlay != null || this.#expPause != null;
		if (this.#expPlay != null && (s === S.PLAYING || now > this.#expPlay)) this.#expPlay = null;
		if (this.#expPause != null && (s === S.PAUSED || now > this.#expPause)) this.#expPause = null;
		let rateOurs = false;
		if (this.#expRate) {
			if (Math.abs(r - this.#expRate.rate) < 0.01) {
				this.#expRate = null;
				rateOurs = true;
			} else if (now > this.#expRate.until) this.#expRate = null;
		}
		const seeking = !!this.pendingSeek();

		if (!this.#o.detect || !prev) return;
		if (this.#o.hidden?.()) {
			this.#graceUntil = now + VISIBLE_GRACE_MS;
			if (this.#window) {
				this.#closeWindow();
				this.#release();
			}
			return;
		}
		if (now < this.#graceUntil) return;

		if (this.#window) {
			this.#decide(now, s, t);
			return;
		}
		// Ours in flight (a seek that landed in this very sample still explains its jump).
		if (ours || seeking) return;

		const roomPlaying = this.#o.roomPlaying();
		if (!this.#armed) {
			const settled = roomPlaying ? s === S.PLAYING : s === S.PAUSED || s === S.CUED;
			if (!settled) {
				this.#armSince = null;
				return;
			}
			this.#armSince ??= now;
			if (now - this.#armSince >= ARM_MS) this.#armed = true;
			return;
		}

		if (Math.abs(r - prev.r) > 0.001 && !rateOurs) {
			this.#emit({ type: 'rate', rate: r });
			return;
		}
		if (s === S.ENDED || s === S.UNSTARTED || s === S.CUED) return;

		const expected = prev.t + (prev.s === S.PLAYING ? ((now - prev.at) / 1000) * prev.r : 0);
		const jumped = Math.abs(t - expected) > JUMP_S;

		if (s === S.PAUSED && prev.s !== S.PAUSED) {
			// A seek by key reports PAUSED already at the new time.
			if (jumped) {
				if (roomPlaying) return this.#open('seek', now, t, true);
				return this.#emit({ type: 'seek', position: t });
			}
			if (roomPlaying) this.#open('pause', now, t, true);
			return;
		}
		if (s === S.PLAYING && prev.s !== S.PLAYING && !roomPlaying) {
			return this.#emit({ type: 'play', position: t });
		}
		if (jumped) {
			// A click or drag on the seek bar: BUFFERING at the new time; wait until it plays.
			if (roomPlaying && s === S.BUFFERING) return this.#open('seek', now, t, false);
			this.#emit({ type: 'seek', position: t });
		}
	}

	#open(kind: Window['kind'], now: number, from: number, paused: boolean) {
		this.#window = {
			kind,
			from,
			pausedSince: paused ? now : null,
			max: now + (kind === 'seek' ? SEEK_DECISION_MAX_MS : DECISION_MAX_MS)
		};
		this.#schedule(paused ? DECISION_MS : 100);
	}

	#decide(now: number, s: YTState, t: number) {
		const w = this.#window!;
		if (s === S.PAUSED) w.pausedSince ??= now;
		else w.pausedSince = null;
		if (w.kind === 'pause' && Math.abs(t - w.from) > JUMP_S) {
			// Paused, then moved: a drag on the seek bar (or a key seek). Wait until it plays.
			w.kind = 'seek';
			w.max = Math.min(w.max, now + SEEK_DECISION_MAX_MS);
		}
		if (s === S.PLAYING) {
			this.#closeWindow();
			if (w.kind === 'seek') return this.#emit({ type: 'seek', position: t });
			// Paused and resumed at the same spot within the window: nothing happened.
			return this.#release();
		}
		if (s === S.PAUSED && now - w.pausedSince! >= DECISION_MS) {
			this.#closeWindow();
			// Someone else paused the room meanwhile: nothing left to say.
			if (!this.#o.roomPlaying()) return this.#release();
			// A pause carries its position: after a move it is a pause there.
			return this.#emit({ type: 'pause', position: t });
		}
		if (s !== S.PAUSED && s !== S.BUFFERING) {
			this.#closeWindow();
			return this.#release();
		}
		if (now >= w.max) {
			this.#closeWindow();
			// A seek still loading goes out from where the embed is; a resume still loading is
			// buffering, never intent.
			if (w.kind === 'seek') return this.#emit({ type: 'seek', position: t });
			return this.#release();
		}
		const left = s === S.PAUSED ? w.pausedSince! + DECISION_MS - now : 100;
		this.#schedule(Math.max(1, Math.min(left, w.max - now)));
	}

	#schedule(ms: number) {
		if (this.#timer) clearTimeout(this.#timer);
		this.#timer = setTimeout(() => {
			this.#timer = null;
			this.sample();
		}, ms);
	}

	#closeWindow() {
		if (this.#timer) clearTimeout(this.#timer);
		this.#timer = null;
		this.#window = null;
	}

	#emit(i: YouTubeIntent) {
		if (i.type === 'play') this.#want = true;
		if (i.type === 'pause') this.#want = false;
		const accepted = this.#o.onIntent?.(i) ?? false;
		// The room takes the new play state optimistically; until it shows, keep the engine off.
		if (accepted && (i.type === 'play' || i.type === 'pause')) {
			this.#hold = { kind: i.type, until: this.#now() + INTENT_HOLD_MS };
		}
		this.#release();
	}

	#release() {
		this.#o.onRelease?.();
	}
}
