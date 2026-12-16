/**
 * Reactions (DESIGN §8.3): the client keeps under the server's limit (5 per 3 s per
 * connection, PROTOCOL §5.3) so a burst of taps never turns into error toasts.
 */
import { REACTIONS } from '../api/types';

export const REACTION_LIMIT = 5;
export const REACTION_WINDOW_MS = 3000;
/** How long a reaction floats over the picture. */
export const REACTION_SHOW_MS = 2000;

export type Reaction = (typeof REACTIONS)[number];

export function isReaction(s: string): s is Reaction {
	return (REACTIONS as readonly string[]).includes(s);
}

/** Sliding-window limiter: at most `limit` hits in any `windowMs`. */
export class RateWindow {
	readonly limit: number;
	readonly windowMs: number;
	#hits: number[] = [];
	#now: () => number;

	constructor(limit = REACTION_LIMIT, windowMs = REACTION_WINDOW_MS, now: () => number = Date.now) {
		this.limit = limit;
		this.windowMs = windowMs;
		this.#now = now;
	}

	#prune(t: number) {
		while (this.#hits.length && t - this.#hits[0] >= this.windowMs) this.#hits.shift();
	}

	/** Records a hit when allowed; false when the limit is reached. */
	tryHit(): boolean {
		const t = this.#now();
		this.#prune(t);
		if (this.#hits.length >= this.limit) return false;
		this.#hits.push(t);
		return true;
	}

	/** Milliseconds until the next hit is allowed (0 = now). */
	waitMs(): number {
		const t = this.#now();
		this.#prune(t);
		if (this.#hits.length < this.limit) return 0;
		return this.#hits[0] + this.windowMs - t;
	}
}
