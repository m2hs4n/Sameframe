/**
 * Player adapter interface — the extension point for media sources (ARCHITECTURE §7).
 *
 * An adapter wraps one concrete player (HTML5 <video>/<audio>, the YouTube IFrame player, …)
 * behind a small imperative API that the sync driver controls. Adapters never decide what
 * the room does: they report state and, only where the native UI is the player's own (YouTube),
 * user intent detected by reconciliation.
 */
import type { Media } from '../api/types';
import type { PlayerSnapshot, SyncCapabilities } from '../room/sync';

export type PlayerErrorKind =
	/** The browser can't decode / load this media. */
	| 'unsupported'
	/** Network failure fetching the media. */
	| 'network'
	/** YouTube: the owner disabled embedding (errors 101 / 150). */
	| 'embed_refused'
	/** YouTube: video not found / private (100). */
	| 'not_found'
	| 'unknown';

export type PlayerError = { kind: PlayerErrorKind; message: string };

/** Intent detected from a native player UI (YouTube only). */
export type PlayerIntent =
	| { type: 'play'; position: number }
	| { type: 'pause'; position: number }
	| { type: 'seek'; position: number };

export type AdapterEvents = {
	/** Metadata known; the adapter accepts commands. */
	ready: () => void;
	/** Something the sync engine should look at changed (play/pause/seek/stall/resume). */
	change: () => void;
	/** Duration became known (or changed). */
	duration: (seconds: number) => void;
	/** Reached the end locally. */
	ended: () => void;
	error: (error: PlayerError) => void;
	/** A user acted on the native UI (YouTube). The owner of the adapter decides what to do. */
	intent: (intent: PlayerIntent) => void;
	/** The media's own volume/mute changed (e.g. muted autoplay fallback). */
	volume: () => void;
};

export type PlayResult = 'ok' | 'blocked' | 'failed';

export interface PlayerAdapter {
	readonly kind: 'html5' | 'youtube';
	readonly capabilities: SyncCapabilities;

	/** Loads media; resolves when the adapter has started loading (not necessarily ready). */
	load(media: Media): Promise<void>;
	/** Starts playback. Resolves 'blocked' when the autoplay policy refused it. */
	play(): Promise<PlayResult>;
	pause(): void;
	seek(seconds: number): void;
	setRate(rate: number): void;
	setVolume(volume: number): void;
	setMuted(muted: boolean): void;

	snapshot(): PlayerSnapshot;
	readonly volume: number;
	readonly muted: boolean;
	/** Buffered ranges in seconds (HTML5); empty when unknown. */
	buffered(): [number, number][];

	on<E extends keyof AdapterEvents>(event: E, fn: AdapterEvents[E]): () => void;
	destroy(): void;
}

/** A minimal typed emitter shared by adapters. */
export class Emitter {
	#map = new Map<string, Set<(...args: unknown[]) => void>>();

	on<E extends keyof AdapterEvents>(event: E, fn: AdapterEvents[E]): () => void {
		let set = this.#map.get(event);
		if (!set) this.#map.set(event, (set = new Set()));
		const f = fn as (...args: unknown[]) => void;
		set.add(f);
		return () => set.delete(f);
	}

	emit<E extends keyof AdapterEvents>(event: E, ...args: Parameters<AdapterEvents[E]>) {
		for (const fn of this.#map.get(event) ?? []) {
			try {
				fn(...args);
			} catch (e) {
				console.error(e);
			}
		}
	}

	clear() {
		this.#map.clear();
	}
}
