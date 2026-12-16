/**
 * Who is speaking: one shared `AudioContext`, one `AnalyserNode` per voice (nothing is played
 * through it), sampled at 5 Hz and paused while the tab is hidden.
 */

export const SPEAKING_TICK_MS = 200;
/** RMS level of the time-domain signal counted as speech. */
export const SPEAKING_THRESHOLD = 0.02;
/** Keep the ring on this long after the last loud sample (no flicker between words). */
export const SPEAKING_HOLD_MS = 600;

/** Root mean square of a sample buffer. */
export function rms(buf: ArrayLike<number>): number {
	let sum = 0;
	for (let i = 0; i < buf.length; i++) sum += buf[i] * buf[i];
	return buf.length ? Math.sqrt(sum / buf.length) : 0;
}

/** The next "loud until" time for one voice. */
export function holdUntil(level: number, now: number, until: number): number {
	return level >= SPEAKING_THRESHOLD ? now + SPEAKING_HOLD_MS : until;
}

type Voice = {
	track: MediaStreamTrack;
	src: MediaStreamAudioSourceNode;
	an: AnalyserNode;
	buf: Float32Array<ArrayBuffer>;
	until: number;
};

export class SpeakingMeter {
	speaking: ReadonlySet<string> = new Set();
	#ctx: AudioContext | null = null;
	#voices = new Map<string, Voice>();
	#timer: ReturnType<typeof setInterval> | null = null;
	#onChange: (s: ReadonlySet<string>) => void;

	constructor(onChange: (s: ReadonlySet<string>) => void) {
		this.#onChange = onChange;
		document.addEventListener('visibilitychange', this.#onVisibility);
	}

	/** Matches the analysed voices to `tracks` (key → live audio track). */
	sync(tracks: Map<string, MediaStreamTrack>) {
		for (const [key, v] of this.#voices) {
			if (tracks.get(key) !== v.track) this.#drop(key, v);
		}
		for (const [key, track] of tracks) {
			if (this.#voices.has(key) || track.readyState === 'ended') continue;
			const ctx = this.#context();
			if (!ctx) return;
			try {
				const src = ctx.createMediaStreamSource(new MediaStream([track]));
				const an = ctx.createAnalyser();
				an.fftSize = 512;
				src.connect(an);
				this.#voices.set(key, {
					track,
					src,
					an,
					buf: new Float32Array(an.fftSize),
					until: 0
				});
			} catch {
				/* not analysable (e.g. no audio flowing yet) */
			}
		}
		this.#schedule();
	}

	destroy() {
		document.removeEventListener('visibilitychange', this.#onVisibility);
		if (this.#timer) clearInterval(this.#timer);
		this.#timer = null;
		for (const [key, v] of this.#voices) this.#drop(key, v);
		void this.#ctx?.close().catch(() => {});
		this.#ctx = null;
		this.#set(new Set());
	}

	#context(): AudioContext | null {
		if (this.#ctx) return this.#ctx;
		const Ctx =
			globalThis.AudioContext ??
			(globalThis as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
		if (!Ctx) return null;
		this.#ctx = new Ctx();
		void this.#ctx.resume().catch(() => {});
		return this.#ctx;
	}

	#drop(key: string, v: Voice) {
		try {
			v.src.disconnect();
		} catch {
			/* already disconnected */
		}
		this.#voices.delete(key);
	}

	#schedule() {
		const run = this.#voices.size > 0 && !document.hidden;
		if (run && !this.#timer) this.#timer = setInterval(this.#tick, SPEAKING_TICK_MS);
		else if (!run && this.#timer) {
			clearInterval(this.#timer);
			this.#timer = null;
			this.#set(new Set());
		}
	}

	#onVisibility = () => this.#schedule();

	#tick = () => {
		if (this.#ctx?.state === 'suspended') void this.#ctx.resume().catch(() => {});
		const now = performance.now();
		const next = new Set<string>();
		for (const [key, v] of this.#voices) {
			if (!v.track.enabled || v.track.readyState === 'ended') {
				v.until = 0;
				continue;
			}
			v.an.getFloatTimeDomainData(v.buf);
			v.until = holdUntil(rms(v.buf), now, v.until);
			if (v.until > now) next.add(key);
		}
		this.#set(next);
	};

	#set(next: Set<string>) {
		const cur = this.speaking;
		if (cur.size === next.size && [...next].every((k) => cur.has(k))) return;
		this.speaking = next;
		this.#onChange(next);
	}
}
