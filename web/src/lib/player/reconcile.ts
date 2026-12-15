/**
 * User-intent detection for players with their own native controls (YouTube), by
 * reconciliation (ARCHITECTURE §5.4):
 *
 * A state change (playing ↔ paused) or a time jump (> 1 s discontinuity between two 250 ms
 * polls) that the adapter did not cause itself within the last 800 ms, while the page is
 * visible, is user intent. Pure: everything is passed in, so it is unit-testable.
 */
import type { PlayerIntent } from './adapter';

export const POLL_MS = 250;
export const JUMP_THRESHOLD = 1.0;
export const SELF_WINDOW_MS = 800;

export type PollState = 'playing' | 'paused' | 'buffering' | 'ended' | 'other';

export type Poll = {
	/** Local monotonic ms. */
	now: number;
	state: PollState;
	/** Player time (s). */
	time: number;
	/** Current playback rate. */
	rate: number;
	/** document.visibilityState === 'visible' */
	visible: boolean;
};

export class IntentReconciler {
	#prev: Poll | null = null;
	#lastSelfAt = -Infinity;
	/** Last settled play state (ignores buffering / other transient states). */
	#settled: 'playing' | 'paused' | null = null;

	/** The adapter itself is about to change the player (play/pause/seek/load). */
	markSelf(now: number) {
		this.#lastSelfAt = now;
	}

	/** Forget history (new media). */
	reset() {
		this.#prev = null;
		this.#settled = null;
	}

	/** Feed one poll; returns the intents detected (usually none). */
	poll(cur: Poll): PlayerIntent[] {
		const prev = this.#prev;
		this.#prev = cur;
		const selfCaused = cur.now - this.#lastSelfAt <= SELF_WINDOW_MS;
		const settledBefore = this.#settled;
		if (cur.state === 'playing' || cur.state === 'paused') this.#settled = cur.state;
		if (!prev || selfCaused || !cur.visible) return [];
		if (cur.state === 'ended' || prev.state === 'ended') return [];

		const intents: PlayerIntent[] = [];

		// Discontinuity: where the player should be had it just kept going.
		const elapsed = Math.max(0, (cur.now - prev.now) / 1000);
		const advancing = prev.state === 'playing';
		const expected = prev.time + (advancing ? elapsed * prev.rate : 0);
		if (Math.abs(cur.time - expected) > JUMP_THRESHOLD) {
			intents.push({ type: 'seek', position: cur.time });
		}

		if (
			(cur.state === 'playing' || cur.state === 'paused') &&
			settledBefore !== null &&
			cur.state !== settledBefore
		) {
			intents.push({ type: cur.state === 'playing' ? 'play' : 'pause', position: cur.time });
		}
		return intents;
	}
}
