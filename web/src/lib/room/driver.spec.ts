import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Playback } from '../api/types';
import type { PlayResult, PlayerAdapter } from '../player/adapter';
import { SyncDriver, TICK_MS, type AutoplayState } from './driver';
import {
	HARD_THRESHOLD_HTML5,
	HARD_THRESHOLD_YOUTUBE,
	type PlayerSnapshot,
	type SyncDecision
} from './sync';

/** A paused element whose play() is refused until `allow` is set. */
function fakeAdapter() {
	const f = {
		allow: false,
		time: 0,
		paused: true,
		seeks: [] as number[],
		plays: 0,
		adapter: null as unknown as PlayerAdapter
	};
	f.adapter = {
		kind: 'html5',
		capabilities: { fineRate: true, hardThreshold: HARD_THRESHOLD_HTML5 },
		load: async () => {},
		play: (): Promise<PlayResult> => {
			f.plays++;
			if (!f.allow) return Promise.resolve('blocked');
			f.paused = false;
			return Promise.resolve('ok');
		},
		pause: () => {
			f.paused = true;
		},
		seek: (s: number) => {
			f.seeks.push(s);
			f.time = s;
		},
		setRate: () => {},
		setVolume: () => {},
		setMuted: () => {},
		snapshot: (): PlayerSnapshot => ({
			ready: true,
			currentTime: f.time,
			paused: f.paused,
			buffering: false,
			seeking: false,
			ended: false,
			duration: 600,
			rate: 1
		}),
		volume: 1,
		muted: false,
		buffered: () => [],
		live: () => false,
		rates: () => null,
		on: () => () => {},
		destroy: () => {}
	};
	return f;
}

describe('SyncDriver autoplay "blocked"', () => {
	beforeEach(() =>
		vi.useFakeTimers({
			toFake: [
				'setTimeout',
				'setInterval',
				'clearTimeout',
				'clearInterval',
				'Date',
				'performance',
				'queueMicrotask'
			]
		})
	);
	afterEach(() => vi.useRealTimers());

	it('leaves the paused element alone, then seeks once when the viewer joins', async () => {
		const f = fakeAdapter();
		const start = Date.now();
		const playback: Playback = {
			media: null,
			playing: true,
			position: 100,
			rate: 1,
			at: start,
			seq: 1
		};
		playback.media = { id: 'm', duration: 600 } as Playback['media'];
		const states: AutoplayState[] = [];
		const driver = new SyncDriver({
			adapter: f.adapter,
			getPlayback: () => playback,
			serverNow: () => Date.now(),
			onAutoplay: (s) => states.push(s)
		});
		driver.start();
		await vi.advanceTimersByTimeAsync(TICK_MS);
		expect(states).toEqual(['blocked']);
		const seeksWhenBlocked = f.seeks.length;
		const playsWhenBlocked = f.plays;

		await vi.advanceTimersByTimeAsync(20_000);
		expect(f.seeks).toHaveLength(seeksWhenBlocked);
		expect(f.plays).toBe(playsWhenBlocked);
		expect(f.time).toBeLessThan(101);

		f.allow = true;
		await driver.userActivate();
		expect(states.at(-1)).toBe('ok');
		expect(f.seeks).toHaveLength(seeksWhenBlocked + 1);
		// Caught up with the room (≈ 120 s now), not left at the old frame.
		expect(f.seeks.at(-1)).toBeGreaterThan(119.5);
		expect(f.paused).toBe(false);
		driver.stop();
	});
});

/**
 * A coarse-rate (YouTube-like) player on a slow cold start: after play() it buffers for
 * `startMs`, then plays from where it was; every seek stalls for `seekStallMs` at the target.
 */
function coarseAdapter(startMs: number, seekStallMs: number) {
	const f = {
		pos: 0,
		/** Local ms from which the position advances; null while paused. */
		runFrom: null as number | null,
		wantPlaying: false,
		seeks: [] as number[],
		adapter: null as unknown as PlayerAdapter
	};
	const now = () => performance.now();
	const time = () =>
		f.runFrom != null && now() > f.runFrom ? f.pos + (now() - f.runFrom) / 1000 : f.pos;
	f.adapter = {
		kind: 'youtube',
		capabilities: { fineRate: false, hardThreshold: HARD_THRESHOLD_YOUTUBE },
		load: async () => {},
		play: (): Promise<PlayResult> => {
			if (!f.wantPlaying) {
				f.wantPlaying = true;
				f.runFrom = now() + startMs;
			}
			return Promise.resolve('ok');
		},
		pause: () => {
			f.pos = time();
			f.wantPlaying = false;
			f.runFrom = null;
		},
		seek: (s: number) => {
			f.seeks.push(s);
			f.pos = s;
			if (f.wantPlaying) f.runFrom = now() + seekStallMs;
		},
		setRate: () => {},
		setVolume: () => {},
		setMuted: () => {},
		snapshot: (): PlayerSnapshot => ({
			ready: true,
			currentTime: time(),
			paused: !f.wantPlaying,
			buffering: f.wantPlaying && f.runFrom != null && now() < f.runFrom,
			seeking: false,
			ended: false,
			duration: 600,
			rate: 1
		}),
		volume: 1,
		muted: false,
		buffered: () => [],
		live: () => false,
		rates: () => null,
		on: () => () => {},
		destroy: () => {}
	};
	return { f, time };
}

describe('SyncDriver: coarse-rate cold start', () => {
	beforeEach(() =>
		vi.useFakeTimers({
			toFake: [
				'setTimeout',
				'setInterval',
				'clearTimeout',
				'clearInterval',
				'Date',
				'performance',
				'queueMicrotask'
			]
		})
	);
	afterEach(() => vi.useRealTimers());

	it('lands a late embed on the room position with one seek; a title update changes nothing', async () => {
		// Measured cold start: the room clock runs 1.2 s before the embed plays its first frame.
		const { f, time } = coarseAdapter(1200, 150);
		const start = Date.now();
		let playback: Playback = {
			media: { id: 'yt', title: 'YouTube video', duration: null } as unknown as Playback['media'],
			playing: true,
			position: 0,
			rate: 1,
			at: start,
			seq: 3
		};
		const decisions: SyncDecision[] = [];
		const driver = new SyncDriver({
			adapter: f.adapter,
			getPlayback: () => playback,
			serverNow: () => Date.now(),
			onDecision: (d) => decisions.push(d)
		});
		driver.start();
		await vi.advanceTimersByTimeAsync(1200 + TICK_MS);
		expect(f.seeks).toHaveLength(1);
		expect(f.seeks[0]).toBeGreaterThan(1.2);
		// The player reports the title: the server re-broadcasts the same media (cause "media").
		playback = {
			...playback,
			media: { ...playback.media!, title: 'Big Buck Bunny' },
			seq: 4
		};
		driver.kick();
		await vi.advanceTimersByTimeAsync(15_000);
		expect(f.seeks).toHaveLength(1);
		const roomAt = (Date.now() - start) / 1000;
		expect(Math.abs(time() - roomAt)).toBeLessThan(0.5);
		expect(decisions.at(-1)!.state).toBe('in-sync');
		driver.stop();
	});

	it('without the stall it needs no seek at all', async () => {
		const { f } = coarseAdapter(300, 150);
		const playback: Playback = {
			media: { id: 'yt', duration: 600 } as Playback['media'],
			playing: true,
			position: 0,
			rate: 1,
			at: Date.now(),
			seq: 1
		};
		const driver = new SyncDriver({
			adapter: f.adapter,
			getPlayback: () => playback,
			serverNow: () => Date.now()
		});
		driver.start();
		await vi.advanceTimersByTimeAsync(15_000);
		expect(f.seeks).toHaveLength(0);
		driver.stop();
	});
});
