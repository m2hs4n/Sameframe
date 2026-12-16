/**
 * Remote call audio. One hidden `<audio>` per remote participant, owned here rather than by
 * a tile, so voices keep playing when the people strip is collapsed, the sidebar is hidden or
 * the layout changes. Volume = call volume × that person's volume; "mute for me" mutes it.
 */

export type AudioEntry = { peerId: string; userId: string; stream: MediaStream };

type SinkElement = HTMLAudioElement & { setSinkId?: (id: string) => Promise<void> };

/** Whether the browser can pick the speaker (`setSinkId`); the choice is hidden otherwise. */
export function sinkSupported(): boolean {
	return typeof HTMLMediaElement !== 'undefined' && 'setSinkId' in HTMLMediaElement.prototype;
}

export class RemoteAudio {
	#els = new Map<string, { el: SinkElement; userId: string; stream: MediaStream }>();
	#host: HTMLElement | null = null;
	#sink: string | null = null;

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

	/** Retries playback after a user gesture (autoplay policies). */
	resume() {
		for (const { el } of this.#els.values()) if (el.paused) el.play().catch(() => {});
	}

	clear() {
		for (const [peerId, x] of this.#els) this.#remove(peerId, x.el);
		this.#host?.remove();
		this.#host = null;
	}

	#create(stream: MediaStream): SinkElement {
		if (!this.#host) {
			this.#host = document.createElement('div');
			this.#host.hidden = true;
			this.#host.dataset.testid = 'call-audio';
			document.body.append(this.#host);
		}
		const el = document.createElement('audio') as SinkElement;
		el.autoplay = true;
		el.srcObject = stream;
		this.#host.append(el);
		void this.#applySink(el);
		el.play().catch(() => {
			/* retried on the next gesture */
		});
		return el;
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
		el.pause();
		el.srcObject = null;
		el.remove();
		this.#els.delete(peerId);
	}
}
