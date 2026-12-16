/**
 * Server clock estimate (ARCHITECTURE §5.2).
 *
 * Clients never trust their wall clock. Over the room socket they send `ping {c}` with a
 * monotonic client time and get `pong {c, s}` back:
 *
 *   rtt    = now - c
 *   offset = s + rtt / 2 - now          serverNow() = localNow() + offset
 *
 * The last 8 samples are kept; the offset of the sample with the lowest RTT wins.
 * Sampling: 5 samples 250 ms apart right after connecting, then one every 10 s.
 */

/** Monotonic milliseconds (unaffected by system clock changes). */
export function localNow(): number {
	return performance.now();
}

export type ClockSample = { rtt: number; offset: number };

export const CLOCK_WINDOW = 8;
export const QUICK_SAMPLES = 5;
export const QUICK_INTERVAL_MS = 250;
export const SLOW_INTERVAL_MS = 10_000;

/** Pure sample bookkeeping; `now` is injected so it is testable. */
export class ClockEstimator {
	#samples: ClockSample[] = [];
	/** Rough offset from `hello.now` until the first pong arrives. */
	#fallback: number | null = null;

	/** Records a pong. Returns the sample (or null if it was nonsensical). */
	addPong(c: number, s: number, now: number): ClockSample | null {
		const rtt = now - c;
		if (!Number.isFinite(rtt) || rtt < 0 || rtt > 60_000) return null;
		const sample = { rtt, offset: s + rtt / 2 - now };
		this.#samples.push(sample);
		if (this.#samples.length > CLOCK_WINDOW) this.#samples.shift();
		return sample;
	}

	/** Uses a server timestamp of unknown latency (e.g. `hello.now`) until pongs arrive. */
	seed(serverMs: number, now: number) {
		this.#fallback = serverMs - now;
	}

	get best(): ClockSample | null {
		let best: ClockSample | null = null;
		for (const s of this.#samples) if (!best || s.rtt < best.rtt) best = s;
		return best;
	}

	get sampleCount() {
		return this.#samples.length;
	}

	/** True once at least one pong has been received. */
	get synced() {
		return this.#samples.length > 0;
	}

	/** serverTime - localTime in ms; 0 before anything is known. */
	get offset(): number {
		return this.best?.offset ?? this.#fallback ?? 0;
	}

	/** Round trip of the best sample (ms), or null. */
	get rtt(): number | null {
		return this.best?.rtt ?? null;
	}

	/** Most recent round trip (ms), or null — what the sync pill shows as latency. */
	get lastRtt(): number | null {
		return this.#samples.at(-1)?.rtt ?? null;
	}

	serverNow(now: number): number {
		return now + this.offset;
	}

	reset() {
		this.#samples = [];
	}
}

/**
 * Drives the ping schedule. `send` transmits `ping {c}`; `onPong` must be fed every pong.
 * Restart it on every (re)connection.
 */
export class ClockSync {
	readonly estimator = new ClockEstimator();
	#timer: ReturnType<typeof setTimeout> | null = null;
	#sent = 0;
	#send: ((c: number) => boolean) | null = null;
	#listeners = new Set<() => void>();

	constructor(private now: () => number = localNow) {}

	serverNow = (): number => this.estimator.serverNow(this.now());

	/**
	 * (Re)starts sampling on a new connection. Old samples are dropped: after a laptop sleeps
	 * or the network changes they describe another path (and possibly a drifted clock), and a
	 * low-RTT one would keep winning. The `hello.now` seed covers the gap until the first pong.
	 */
	start(send: (c: number) => boolean) {
		this.stop();
		this.estimator.reset();
		this.#send = send;
		this.#sent = 0;
		this.#tick();
	}

	stop() {
		if (this.#timer) clearTimeout(this.#timer);
		this.#timer = null;
		this.#send = null;
	}

	seed(serverMs: number) {
		this.estimator.seed(serverMs, this.now());
		this.#emit();
	}

	onPong(c: number, s: number) {
		if (this.estimator.addPong(c, s, this.now())) this.#emit();
	}

	/** Called after each accepted sample (UI: latency pill). */
	subscribe(fn: () => void): () => void {
		this.#listeners.add(fn);
		return () => this.#listeners.delete(fn);
	}

	#emit() {
		for (const fn of this.#listeners) fn();
	}

	#tick = () => {
		if (!this.#send) return;
		this.#send(this.now());
		this.#sent++;
		const next = this.#sent < QUICK_SAMPLES ? QUICK_INTERVAL_MS : SLOW_INTERVAL_MS;
		this.#timer = setTimeout(this.#tick, next);
	};
}
