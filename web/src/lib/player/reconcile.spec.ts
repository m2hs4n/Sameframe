import { describe, expect, it } from 'vitest';
import { IntentReconciler, POLL_MS, SELF_WINDOW_MS, type Poll } from './reconcile';

/** A fake YouTube player timeline fed through the reconciler at 250 ms polls. */
function rig() {
	const r = new IntentReconciler();
	let now = 10_000;
	let time = 0;
	let state: Poll['state'] = 'paused';
	let visible = true;
	const step = (ms = POLL_MS) => {
		now += ms;
		if (state === 'playing') time += ms / 1000;
		return r.poll({ now, state, time, rate: 1, visible });
	};
	return {
		r,
		step,
		set: (p: { state?: Poll['state']; time?: number; visible?: boolean }) => {
			if (p.state) state = p.state;
			if (p.time != null) time = p.time;
			if (p.visible != null) visible = p.visible;
		},
		self: () => r.markSelf(now),
		/** The adapter issues playVideo() / pauseVideo(). */
		command: (want: 'playing' | 'paused') => {
			r.want(want);
			r.markSelf(now);
		},
		get now() {
			return now;
		}
	};
}

describe('IntentReconciler', () => {
	it('reports nothing for steady playback', () => {
		const t = rig();
		t.set({ state: 'playing' });
		for (let i = 0; i < 20; i++) expect(t.step()).toEqual([]);
	});

	it('detects a user pause on the native controls', () => {
		const t = rig();
		t.set({ state: 'playing', time: 5 });
		t.step();
		t.step();
		t.set({ state: 'paused' });
		expect(t.step()).toEqual([{ type: 'pause', position: 5.5 }]);
		expect(t.step()).toEqual([]);
	});

	it('detects a user play', () => {
		const t = rig();
		t.step();
		t.set({ state: 'playing' });
		const out = t.step();
		expect(out.map((i) => i.type)).toEqual(['play']);
	});

	it('detects a jump > 1 s as a seek', () => {
		const t = rig();
		t.set({ state: 'playing', time: 10 });
		t.step();
		t.set({ state: 'paused', time: 60 });
		t.set({ state: 'playing' });
		expect(t.step()).toEqual([{ type: 'seek', position: 60.25 }]);
	});

	it('ignores small discontinuities', () => {
		const t = rig();
		t.set({ state: 'playing', time: 10 });
		t.step();
		t.set({ time: 10.9 });
		expect(t.step()).toEqual([]);
	});

	it('detects a seek while paused', () => {
		const t = rig();
		t.set({ time: 30 });
		t.step();
		t.set({ time: 12 });
		expect(t.step()).toEqual([{ type: 'seek', position: 12 }]);
	});

	it('ignores changes the adapter caused within 800 ms', () => {
		const t = rig();
		t.set({ state: 'playing', time: 10 });
		t.step();
		t.self();
		t.set({ state: 'paused', time: 40 });
		expect(t.step()).toEqual([]);
		// Still within the window.
		expect(t.step(SELF_WINDOW_MS - POLL_MS - 1)).toEqual([]);
		// The self-caused state became the settled one: no late "pause" intent afterwards.
		expect(t.step(POLL_MS)).toEqual([]);
	});

	it('treats changes after the self window as intent again', () => {
		const t = rig();
		t.set({ state: 'playing' });
		t.step();
		t.self();
		t.step(SELF_WINDOW_MS + 1);
		t.set({ state: 'paused' });
		expect(t.step().map((i) => i.type)).toEqual(['pause']);
	});

	it('ignores everything while the page is hidden', () => {
		const t = rig();
		t.set({ state: 'playing' });
		t.step();
		t.set({ visible: false, state: 'paused' });
		expect(t.step()).toEqual([]);
		// Coming back: the hidden pause is not replayed as intent.
		t.set({ visible: true });
		expect(t.step()).toEqual([]);
	});

	it('ignores buffering transitions', () => {
		const t = rig();
		t.set({ state: 'playing', time: 5 });
		t.step();
		t.set({ state: 'buffering' });
		expect(t.step()).toEqual([]);
		t.set({ state: 'playing' });
		expect(t.step()).toEqual([]);
	});

	it('ignores the end of the video', () => {
		const t = rig();
		t.set({ state: 'playing', time: 99 });
		t.step();
		t.set({ state: 'ended', time: 100 });
		expect(t.step()).toEqual([]);
	});

	it('reports seek and play together (clicking the bar of a paused video)', () => {
		const t = rig();
		t.set({ time: 5 });
		t.step();
		t.set({ state: 'playing', time: 50 });
		expect(t.step().map((i) => i.type)).toEqual(['seek', 'play']);
	});

	it('reset() forgets history (new media)', () => {
		const t = rig();
		t.set({ state: 'playing', time: 30 });
		t.step();
		t.r.reset();
		t.set({ time: 0, state: 'paused' });
		expect(t.step()).toEqual([]);
	});

	describe('with the adapter’s requested state', () => {
		it('a remote resume that buffers for 3 s emits nothing', () => {
			const t = rig();
			t.set({ time: 20 });
			t.step();
			t.step();
			t.command('playing');
			t.set({ state: 'buffering' });
			for (let ms = 0; ms < 3000; ms += POLL_MS) expect(t.step()).toEqual([]);
			t.set({ state: 'playing' });
			for (let i = 0; i < 10; i++) expect(t.step()).toEqual([]);
		});

		it('a remote pause that settles late emits nothing', () => {
			const t = rig();
			t.set({ state: 'playing', time: 20 });
			t.step();
			t.command('paused');
			t.set({ state: 'buffering' });
			for (let ms = 0; ms < 2000; ms += POLL_MS) expect(t.step()).toEqual([]);
			t.set({ state: 'paused' });
			for (let i = 0; i < 10; i++) expect(t.step()).toEqual([]);
		});

		it('a user pause while the adapter wants playing emits pause', () => {
			const t = rig();
			t.set({ time: 5 });
			t.step();
			t.command('playing');
			t.set({ state: 'playing' });
			for (let i = 0; i < 8; i++) expect(t.step()).toEqual([]);
			t.set({ state: 'paused' });
			expect(t.step().map((i) => i.type)).toEqual(['pause']);
			expect(t.step()).toEqual([]);
			// …and playing again from the native UI is intent too.
			t.set({ state: 'playing' });
			expect(t.step().map((i) => i.type)).toEqual(['play']);
		});

		it('a user play while the adapter wants paused emits play', () => {
			const t = rig();
			t.set({ state: 'playing', time: 5 });
			t.step();
			t.command('paused');
			t.set({ state: 'paused' });
			for (let i = 0; i < 8; i++) expect(t.step()).toEqual([]);
			t.set({ state: 'playing' });
			expect(t.step().map((i) => i.type)).toEqual(['play']);
		});

		it('still detects jumps (user scrubs) while the adapter wants playing', () => {
			const t = rig();
			t.set({ time: 10 });
			t.step();
			t.command('playing');
			t.set({ state: 'playing' });
			for (let i = 0; i < 8; i++) t.step();
			t.set({ time: 80 });
			expect(t.step()).toEqual([{ type: 'seek', position: 80.25 }]);
		});

		it('emits nothing while the page is hidden', () => {
			const t = rig();
			t.set({ time: 10 });
			t.step();
			t.command('playing');
			t.set({ state: 'playing' });
			for (let i = 0; i < 8; i++) t.step();
			t.set({ visible: false, state: 'paused', time: 50 });
			for (let i = 0; i < 8; i++) expect(t.step()).toEqual([]);
			t.set({ visible: true });
			expect(t.step()).toEqual([]);
		});
	});
});
