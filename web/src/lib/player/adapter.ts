/**
 * Player adapter interface — the extension point for media sources (ARCHITECTURE §7).
 *
 * An adapter wraps one concrete player (HTML5 <video>/<audio>, the YouTube IFrame player, …)
 * behind a small imperative API that the sync driver controls. Adapters never decide what the
 * room does. HTML5 media plays under Sameframe's own control bar, whose buttons, the keyboard
 * shortcuts and Media Session are the only sources of commands; YouTube with its own controls
 * reports intent through its arbiter instead (ARCHITECTURE §5.4).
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
	/** Buffered ranges in seconds; empty when unknown. */
	buffered(): [number, number][];
	/** A live stream without a fixed end (no seek bar). */
	live(): boolean;
	/** The playback rates this player can apply, ascending; null = any rate. */
	rates(): number[] | null;
	/** The media's title as the player learned it (YouTube), or null. */
	title?(): string | null;
	/** Captions this viewer can switch on and off (local), or null when there are none. */
	captions?(): { on: boolean } | null;
	setCaptions?(on: boolean): void;
	/**
	 * The engine must not touch the player right now (YouTube's arbiter is deciding what the
	 * viewer just did). The driver skips its tick meanwhile; the adapter emits `change` after.
	 */
	held?(): boolean;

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
