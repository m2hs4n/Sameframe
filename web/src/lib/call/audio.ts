/**
 * Remote call audio. One hidden `<audio>` per remote participant, owned here rather than by
 * a tile, so voices keep playing when the people strip is collapsed, the sidebar is hidden or
 * the layout changes. Volume = call volume × that person's volume; "mute for me" mutes it.
 *
 * Autoplay: a browser may refuse `play()` without a user gesture (Safari / iOS, someone who
 * joined listen-only). A refused element stays marked blocked — the call bar then offers
 * "Tap to hear the call" — and every blocked element is retried on the next gesture anywhere
 * in the page (one `pointerdown` / `keydown` listener while anything is blocked).
 */

export type AudioEntry = { peerId: string; userId: string; stream: MediaStream };

type SinkElement = HTMLAudioElement & { setSinkId?: (id: string) => Promise<void> };

/** The parts of `document` used here (a seam for the tests). */
export type AudioDocument = Pick<
	Document,
	'createElement' | 'body' | 'addEventListener' | 'removeEventListener'
>;

/** Whether the browser can pick the speaker (`setSinkId`); the choice is hidden otherwise. */
export function sinkSupported(): boolean {
	return typeof HTMLMediaElement !== 'undefined' && 'setSinkId' in HTMLMediaElement.prototype;
}

const GESTURES = ['pointerdown', 'keydown'] as const;

export class RemoteAudio {
	#els = new Map<string, { el: SinkElement; userId: string; stream: MediaStream }>();
	#host: HTMLElement | null = null;
	#sink: string | null = null;
	#doc: AudioDocument;
	#onBlocked: (blocked: boolean) => void;
	/** Elements whose playback the browser refused. */
	#blocked = new Set<HTMLAudioElement>();
	#listening = false;

	constructor(o: { onBlocked?: (blocked: boolean) => void; doc?: AudioDocument } = {}) {
		this.#doc = o.doc ?? document;
		this.#onBlocked = o.onBlocked ?? (() => {});
	}

	/** Some voice can't be heard until the user interacts with the page. */
	get blocked(): boolean {
		return this.#blocked.size > 0;
	}

	/** Makes the elements match `entries`; `gain(userId)` is 0 … 1, 0 when muted for me. */
	sync(entries: AudioEntry[], gain: (userId: string) => number) {
		const keep = new Set(entries.map((e) => e.peerId));
		for (const [peerId, x] of this.#els) {
			if (!keep.has(peerId)) this.#remove(peerId, x.el);
		}
		for (const e of entries) {
			let x = this.#els.get(e.peerId);
			if (!x || x.stream !== e.stream) {
				if (x) this.#remove(e.peerId, x.el);
				x = { el: this.#create(e.stream), userId: e.userId, stream: e.stream };
				this.#els.set(e.peerId, x);
			}
			x.userId = e.userId;
			const g = Math.min(1, Math.max(0, gain(e.userId)));
			x.el.volume = g;
			x.el.muted = g === 0;
		}
	}

	setSink(id: string | null) {
		this.#sink = id;
		for (const { el } of this.#els.values()) void this.#applySink(el);
	}

	/** Retries playback (call it from a user gesture: autoplay policies). */
	resume() {
		for (const { el } of this.#els.values()) if (el.paused) this.#play(el);
	}

	clear() {
		for (const [peerId, x] of this.#els) this.#remove(peerId, x.el);
		this.#host?.remove();
		this.#host = null;
		this.#listen(false);
	}

	#create(stream: MediaStream): SinkElement {
		if (!this.#host) {
			this.#host = this.#doc.createElement('div');
			this.#host.hidden = true;
			this.#host.dataset.testid = 'call-audio';
			this.#doc.body.append(this.#host);
		}
		const el = this.#doc.createElement('audio') as SinkElement;
		el.autoplay = true;
		el.srcObject = stream;
		// Started by itself after all (autoplay allowed later, or a retry worked).
		el.addEventListener('playing', () => this.#setBlocked(el, false));
		this.#host.append(el);
		void this.#applySink(el);
		this.#play(el);
		return el;
	}

	#play(el: HTMLAudioElement) {
		el.play().then(
			() => this.#setBlocked(el, false),
			(e: unknown) => {
				// Removed meanwhile (pause() interrupts play()): nothing to retry.
				if (!this.#owns(el)) return;
				if ((e as { name?: string } | null)?.name === 'AbortError' && !el.paused) return;
				this.#setBlocked(el, true);
			}
		);
	}

	#owns(el: HTMLAudioElement) {
		for (const x of this.#els.values()) if (x.el === el) return true;
		return false;
	}

	#setBlocked(el: HTMLAudioElement, blocked: boolean) {
		const was = this.blocked;
		if (blocked) this.#blocked.add(el);
		else this.#blocked.delete(el);
		this.#listen(this.blocked);
		if (was !== this.blocked) this.#onBlocked(this.blocked);
	}

	#onGesture = () => {
		this.#listen(false);
		for (const el of this.#blocked) this.#play(el);
	};

	/** One-shot gesture listener while anything is blocked (re-armed if the retry fails). */
	#listen(on: boolean) {
		if (on === this.#listening) return;
		this.#listening = on;
		for (const type of GESTURES) {
			if (on) this.#doc.addEventListener(type, this.#onGesture, { capture: true });
			else this.#doc.removeEventListener(type, this.#onGesture, { capture: true });
		}
	}

	async #applySink(el: SinkElement) {
		if (!el.setSinkId) return;
		try {
			await el.setSinkId(this.#sink ?? '');
		} catch {
			/* device gone: the default output keeps playing */
		}
	}

	#remove(peerId: string, el: HTMLAudioElement) {
		this.#els.delete(peerId);
		if (this.#blocked.has(el)) this.#setBlocked(el, false);
		el.pause();
		el.srcObject = null;
		el.remove();
	}
}
