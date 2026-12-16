import { describe, expect, it } from 'vitest';
import { isReaction, RateWindow, REACTION_LIMIT, REACTION_WINDOW_MS } from './reactions';

describe('reaction throttle', () => {
	it('allows 5 per 3 s, like the server', () => {
		let now = 1000;
		const w = new RateWindow(REACTION_LIMIT, REACTION_WINDOW_MS, () => now);
		const hits = Array.from({ length: 7 }, () => w.tryHit());
		expect(hits).toEqual([true, true, true, true, true, false, false]);
		expect(w.waitMs()).toBe(3000);
		now += 2999;
		expect(w.tryHit()).toBe(false);
		now += 1;
		expect(w.waitMs()).toBe(0);
		expect(Array.from({ length: 6 }, () => w.tryHit())).toEqual([
			true,
			true,
			true,
			true,
			true,
			false
		]);
	});

	it('knows the eight reactions', () => {
		expect(isReaction('🎉')).toBe(true);
		expect(isReaction('❤️')).toBe(true);
		expect(isReaction('💩')).toBe(false);
	});
});
