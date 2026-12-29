/**
 * Pure helpers of the resumable uploader (PROTOCOL §2.7): chunk planning, error
 * classification, retry backoff and smoothed speed / ETA. No I/O, no Svelte — unit-tested.
 */
import { ApiError } from '../api/client';
import { isPlanLimit } from '../billing/storage';
import { conflictOffset } from '../api/uploads';

/** Largest chunk the server accepts (PROTOCOL §2.7). */
export const MAX_CHUNK = 64 * 1024 * 1024;
/** Used when the server does not recommend a chunk size. */
export const DEFAULT_CHUNK = 8 * 1024 * 1024;

/** The byte range [start, end) of the next chunk, or null when everything was sent. */
export function nextChunk(
	offset: number,
	size: number,
	chunkSize: number
): { start: number; end: number } | null {
	if (offset >= size) return null;
	const step = Math.min(MAX_CHUNK, chunkSize > 0 ? chunkSize : DEFAULT_CHUNK);
	const start = Math.max(0, offset);
	return { start, end: Math.min(size, start + step) };
}

/**
 * Exponential backoff with jitter: ~1 s, 2 s, 4 s … capped at `max`.
 * `attempt` starts at 1 for the first retry.
 */
export function backoffDelay(
	attempt: number,
	{ base = 1000, max = 30_000, random = Math.random } = {}
): number {
	const exp = Math.min(max, base * 2 ** Math.max(0, attempt - 1));
	// ±20 % jitter so many tabs/uploads don't retry in lock-step.
	return Math.round(exp * (0.8 + random() * 0.4));
}

export type ErrorAction =
	/** Paused or cancelled by the user — not an error. */
	| { kind: 'aborted' }
	/** The server holds a different offset; continue from it (null → ask the server). */
	| { kind: 'conflict'; offset: number | null }
	/** The upload session is gone (expired, server data wiped): start a new one. */
	| { kind: 'missing' }
	/** Transient (network, 5xx, 429, 408): wait and try again. `message` names the cause. */
	| { kind: 'retry'; message: string }
	/** Permanent: stop and show the message. */
	| {
			kind: 'fatal';
			message: string;
			/** A plan limit (`402`, `413 quota_exceeded`): a bigger plan would help. */
			planLimit?: true;
	  };

const FATAL_MESSAGES: Partial<Record<number, string>> = {
	401: 'Your session ended. Sign in again, then resume.',
	403: 'You are not allowed to upload files.',
	413: 'This file is larger than the server allows.',
	415: 'This type of file can’t be uploaded.'
};

/** Decide what to do about an error thrown by one of the upload calls. */
export function classifyError(e: unknown): ErrorAction {
	if (!(e instanceof ApiError)) {
		return { kind: 'retry', message: 'Something went wrong.' };
	}
	if (e.code === 'aborted') return { kind: 'aborted' };
	if (e.code === 'network' || e.status === 0) {
		return { kind: 'retry', message: 'Connection lost.' };
	}
	if (e.status === 409) return { kind: 'conflict', offset: conflictOffset(e) };
	if (e.status === 404) return { kind: 'missing' };
	if (e.status === 429) return { kind: 'retry', message: e.message || 'The server is busy.' };
	if (e.status === 408 || e.status >= 500) {
		return { kind: 'retry', message: 'The server had a problem.' };
	}
	const fallback = FATAL_MESSAGES[e.status];
	// Prefer the server's own words (DESIGN §7) except where ours are clearer.
	if (e.status === 401) return { kind: 'fatal', message: fallback! };
	return {
		kind: 'fatal',
		message: e.message || fallback || 'The upload was refused.',
		...(isPlanLimit(e) ? { planLimit: true as const } : {})
	};
}

/**
 * Exponentially weighted moving average of the transfer rate. Feed it the total byte
 * count whenever it changes; it ignores samples closer than `minInterval` ms together so
 * bursty progress events don't make the number jump around.
 */
export class SpeedMeter {
	#lastBytes: number | null = null;
	#lastTime = 0;
	#rate: number | null = null;
	readonly #alpha: number;
	readonly #minInterval: number;

	constructor({ alpha = 0.25, minInterval = 400 } = {}) {
		this.#alpha = alpha;
		this.#minInterval = minInterval;
	}

	/** Bytes per second, or null until there is a measurement. */
	get rate(): number | null {
		return this.#rate;
	}

	sample(totalBytes: number, now: number): number | null {
		if (this.#lastBytes === null || totalBytes < this.#lastBytes) {
			this.#lastBytes = totalBytes;
			this.#lastTime = now;
			return this.#rate;
		}
		const dt = now - this.#lastTime;
		if (dt < this.#minInterval) return this.#rate;
		const instant = ((totalBytes - this.#lastBytes) * 1000) / dt;
		this.#rate = this.#rate === null ? instant : this.#rate + this.#alpha * (instant - this.#rate);
		this.#lastBytes = totalBytes;
		this.#lastTime = now;
		return this.#rate;
	}

	/** Forget the baseline (after a pause or a retry) but keep the smoothed rate. */
	rebase() {
		this.#lastBytes = null;
	}

	reset() {
		this.#lastBytes = null;
		this.#rate = null;
	}
}

/** Seconds left at `rate` bytes/s, or null when unknown / stalled. */
export function etaSeconds(remaining: number, rate: number | null): number | null {
	if (rate === null || rate < 1 || remaining < 0) return null;
	return remaining / rate;
}

/** Compact ETA for the upload tray: `<1 min left`, `4 min left`, `1 h 5 min left`. */
export function shortEta(seconds: number | null): string {
	if (seconds === null || !Number.isFinite(seconds) || seconds < 0) return '';
	if (seconds < 60) return '<1 min left';
	const mins = Math.round(seconds / 60);
	if (mins < 60) return `${mins} min left`;
	const h = Math.floor(mins / 60);
	return mins % 60 ? `${h} h ${mins % 60} min left` : `${h} h left`;
}

/** Key identifying "the same file" across page reloads, for resuming. */
export function fileFingerprint(
	f: { name: string; size: number; lastModified: number },
	folderId: string | null
): string {
	return `${folderId ?? ''}\u0000${f.name}\u0000${f.size}\u0000${f.lastModified}`;
}
