import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Playback } from '../api/types';
import type { PlayResult, PlayerAdapter } from '../player/adapter';
import { SyncDriver, TICK_MS, type AutoplayState } from './driver';
import { HARD_THRESHOLD_HTML5, type PlayerSnapshot } from './sync';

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
