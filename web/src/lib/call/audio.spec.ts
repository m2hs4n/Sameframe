import { describe, expect, it } from 'vitest';
import { RemoteAudio, type AudioDocument } from './audio';
import { flush } from './fakes';

/** A `<audio>` whose play() the test answers: refused (autoplay policy) or allowed. */
class FakeAudio {
	paused = true;
	volume = 1;
	muted = false;
	autoplay = false;
	srcObject: unknown = null;
	plays = 0;
	#listeners = new Map<string, () => void>();
	constructor(private page: FakePage) {}
	play() {
		this.plays++;
		if (!this.page.allowed) {
			const e = Object.assign(new Error('autoplay'), { name: 'NotAllowedError' });
			return Promise.reject(e);
		}
		this.paused = false;
		this.#listeners.get('playing')?.();
		return Promise.resolve();
	}
	pause() {
		this.paused = true;
	}
	remove() {}
	addEventListener(type: string, fn: () => void) {
		this.#listeners.set(type, fn);
	}
}

class FakePage {
	allowed = false;
	listeners = new Map<string, Set<() => void>>();
	audios: FakeAudio[] = [];
	doc: AudioDocument = {
		createElement: ((tag: string) => {
			if (tag !== 'audio')
				return { hidden: false, dataset: {}, append: () => {}, remove: () => {} };
			const a = new FakeAudio(this);
			this.audios.push(a);
			return a;
		}) as unknown as Document['createElement'],
		body: { append: () => {} } as unknown as HTMLElement,
		addEventListener: ((type: string, fn: () => void) => {
			if (!this.listeners.has(type)) this.listeners.set(type, new Set());
			this.listeners.get(type)!.add(fn);
		}) as Document['addEventListener'],
		removeEventListener: ((type: string, fn: () => void) => {
			this.listeners.get(type)?.delete(fn);
		}) as Document['removeEventListener']
	};
	count(type: string) {
		return this.listeners.get(type)?.size ?? 0;
	}
	gesture(type = 'pointerdown') {
		for (const fn of [...(this.listeners.get(type) ?? [])]) fn();
	}
}

const stream = () => ({}) as MediaStream;

describe('RemoteAudio', () => {
	it('keeps a refused voice blocked and retries it on the next gesture anywhere', async () => {
		const page = new FakePage();
		const states: boolean[] = [];
		const audio = new RemoteAudio({ doc: page.doc, onBlocked: (b) => states.push(b) });
		audio.sync([{ peerId: 'p1', userId: 'u1', stream: stream() }], () => 1);
		await flush();
		expect(audio.blocked).toBe(true);
		expect(states).toEqual([true]);
		expect(page.count('pointerdown')).toBe(1);
		expect(page.count('keydown')).toBe(1);

		// A gesture that still isn't enough: blocked, listening again.
		page.gesture('keydown');
		await flush();
		expect(page.audios[0].plays).toBe(2);
		expect(audio.blocked).toBe(true);
		expect(page.count('pointerdown')).toBe(1);

		page.allowed = true;
		page.gesture();
		await flush();
		expect(page.audios[0].paused).toBe(false);
		expect(audio.blocked).toBe(false);
		expect(states).toEqual([true, false]);
		expect(page.count('pointerdown')).toBe(0);
		expect(page.count('keydown')).toBe(0);
	});

	it('a blocked voice that leaves clears the state; allowed playback never blocks', async () => {
		const page = new FakePage();
		const audio = new RemoteAudio({ doc: page.doc });
		audio.sync([{ peerId: 'p1', userId: 'u1', stream: stream() }], () => 1);
		await flush();
		expect(audio.blocked).toBe(true);
		audio.sync([], () => 1);
		expect(audio.blocked).toBe(false);
		expect(page.count('pointerdown')).toBe(0);

		page.allowed = true;
		audio.sync([{ peerId: 'p2', userId: 'u2', stream: stream() }], () => 1);
		await flush();
		expect(audio.blocked).toBe(false);
		expect(page.count('pointerdown')).toBe(0);
		audio.clear();
	});
});
