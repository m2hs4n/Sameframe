import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
	CLOCK_WINDOW,
	ClockEstimator,
	ClockSync,
	QUICK_INTERVAL_MS,
	SLOW_INTERVAL_MS
} from './clock';

describe('ClockEstimator', () => {
	it('computes offset = s + rtt/2 - now', () => {
		const c = new ClockEstimator();
		// sent at local 1000, server stamped 50_060, received at local 1100 → rtt 100
		const s = c.addPong(1000, 50_060, 1100);
		expect(s).toEqual({ rtt: 100, offset: 50_060 + 50 - 1100 });
		expect(c.serverNow(2000)).toBe(2000 + 49_010);
	});

	it('uses the sample with the lowest RTT among the last 8', () => {
		const c = new ClockEstimator();
		c.addPong(0, 10_000 + 100, 200); // rtt 200, offset 10_000
		c.addPong(1000, 11_020 + 10, 1040); // rtt 40, offset 10_010
		c.addPong(2000, 12_000 + 150, 2300); // rtt 300
		expect(c.rtt).toBe(40);
		expect(c.offset).toBe(10_010);
		expect(c.lastRtt).toBe(300);
	});

	it('forgets samples beyond the window', () => {
		const c = new ClockEstimator();
		c.addPong(0, 5, 10); // rtt 10 — the best, but will roll out
		for (let i = 1; i <= CLOCK_WINDOW; i++) c.addPong(i * 1000, i * 1000 + 500, i * 1000 + 50);
		expect(c.sampleCount).toBe(CLOCK_WINDOW);
		expect(c.rtt).toBe(50);
	});

	it('rejects nonsensical samples', () => {
		const c = new ClockEstimator();
		expect(c.addPong(2000, 1, 1000)).toBeNull();
		expect(c.addPong(Number.NaN, 1, 1000)).toBeNull();
		expect(c.synced).toBe(false);
	});

	it('falls back to a seed until the first pong', () => {
		const c = new ClockEstimator();
		expect(c.offset).toBe(0);
		c.seed(90_000, 1000);
		expect(c.offset).toBe(89_000);
		c.addPong(1000, 90_010, 1020);
		expect(c.offset).toBe(90_010 + 10 - 1020);
	});
});

describe('ClockSync schedule', () => {
	beforeEach(() => vi.useFakeTimers());
	afterEach(() => vi.useRealTimers());

	it('takes 5 samples 250 ms apart, then one every 10 s', () => {
		let t = 0;
		const sync = new ClockSync(() => t);
		const sent: number[] = [];
		sync.start((c) => {
			sent.push(c);
			return true;
		});
		expect(sent).toHaveLength(1);
		for (let i = 0; i < 4; i++) {
			t += QUICK_INTERVAL_MS;
			vi.advanceTimersByTime(QUICK_INTERVAL_MS);
		}
		expect(sent).toEqual([0, 250, 500, 750, 1000]);
		t += QUICK_INTERVAL_MS;
		vi.advanceTimersByTime(QUICK_INTERVAL_MS);
		expect(sent).toHaveLength(5);
		vi.advanceTimersByTime(SLOW_INTERVAL_MS - QUICK_INTERVAL_MS);
		expect(sent).toHaveLength(6);
		vi.advanceTimersByTime(SLOW_INTERVAL_MS);
		expect(sent).toHaveLength(7);
		sync.stop();
		vi.advanceTimersByTime(SLOW_INTERVAL_MS * 3);
		expect(sent).toHaveLength(7);
	});

	it('forgets old samples when restarted (reconnect after sleep)', () => {
		let t = 1000;
		const sync = new ClockSync(() => t);
		sync.start(() => true);
		t = 1010;
		sync.onPong(1000, 50_005); // rtt 10 → offset 49_000
		expect(sync.estimator.offset).toBe(49_000);
		sync.stop();
		// Hours later the clocks have drifted; the new connection's samples must win even
		// though their RTT is worse.
		t = 10_000_000;
		sync.start(() => true);
		expect(sync.estimator.sampleCount).toBe(0);
		sync.seed(10_060_000);
		expect(sync.estimator.offset).toBe(60_000);
		t = 10_000_200;
		sync.onPong(10_000_000, 10_060_300); // rtt 200 → offset 60_200
		expect(sync.estimator.offset).toBe(60_200);
		sync.stop();
	});

	it('notifies subscribers on accepted pongs', () => {
		let t = 100;
		const sync = new ClockSync(() => t);
		const fn = vi.fn();
		sync.subscribe(fn);
		t = 130;
		sync.onPong(100, 5000);
		expect(fn).toHaveBeenCalledTimes(1);
		expect(sync.serverNow()).toBe(5000 + 15);
	});
});
