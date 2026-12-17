import { describe, expect, it } from 'vitest';
import type { Media, Playback } from '../api/types';
import {
	COARSE_SETTLE_MS,
	COARSE_TOLERANCE,
	decide,
	END_EPSILON,
	FINE_THRESHOLD,
	HARD_THRESHOLD_HTML5,
	HARD_THRESHOLD_YOUTUBE,
	initialMemory,
	LEAD_MEASURE_DELAY_MS,
	MAX_NUDGE,
	nudgedRate,
	PAUSED_TOLERANCE,
	rawTarget,
	SEEK_COOLDOWN_MS,
	SEEK_MIN_GAP_MS,
	targetPosition,
	WIDEN_FOR_MS,
	type EngineMemory,
	type PlayerSnapshot,
	type SyncCapabilities,
	type SyncInput
} from './sync';

const media: Media = {
	id: 'm1',
	source: 'direct',
	kind: 'video',
	url: 'https://example.com/a.mp4',
	ref: null,
	title: 'A',
	thumbnail: null,
	duration: 100,
	addedBy: { id: 'u', name: 'U', avatarColor: '#ffffff' },
	addedAt: 0,
	subtitles: []
};

const HTML5: SyncCapabilities = { fineRate: true, hardThreshold: HARD_THRESHOLD_HTML5 };
const YT: SyncCapabilities = { fineRate: false, hardThreshold: HARD_THRESHOLD_YOUTUBE };

/** Server time 1_000_000; playback anchored there unless overridden. */
const T0 = 1_000_000;

function pb(p: Partial<Playback> = {}): Playback {
	return { media, playing: true, position: 10, rate: 1, at: T0, seq: 1, ...p };
}

function snap(p: Partial<PlayerSnapshot> = {}): PlayerSnapshot {
	return {
		ready: true,
		currentTime: 10,
		paused: false,
		buffering: false,
		seeking: false,
		ended: false,
		duration: 100,
		rate: 1,
		...p
	};
}

function input(p: Partial<SyncInput> = {}): SyncInput {
	return {
		playback: pb(),
		serverNow: T0,
		now: 50_000,
		player: snap(),
		capabilities: HTML5,
		memory: initialMemory(),
		...p
	};
}

describe('target position', () => {
	it('advances with time and rate while playing', () => {
		expect(rawTarget(pb(), T0 + 2000)).toBeCloseTo(12);
		expect(rawTarget(pb({ rate: 1.5 }), T0 + 2000)).toBeCloseTo(13);
	});
	it('is fixed while paused', () => {
		expect(rawTarget(pb({ playing: false }), T0 + 60_000)).toBe(10);
	});
	it('is negative during a future lead-in and clamps to 0', () => {
		const p = pb({ position: 0, at: T0 + 1500 });
		expect(rawTarget(p, T0)).toBeCloseTo(-1.5);
		expect(targetPosition(p, T0)).toBe(0);
	});
	it('clamps to the duration', () => {
		expect(targetPosition(pb(), T0 + 500_000)).toBe(100);
		expect(targetPosition(pb({ media: { ...media, duration: null } }), T0 + 500_000)).toBeCloseTo(
			510
		);
		expect(targetPosition(pb({ media: { ...media, duration: null } }), T0 + 500_000, 50)).toBe(50);
	});
});

describe('nudgedRate', () => {
	it('is proportional to drift and saturates at ±10 %', () => {
		expect(nudgedRate(1, 0.1)).toBeCloseTo(0.95);
		expect(nudgedRate(1, -0.1)).toBeCloseTo(1.05);
		expect(nudgedRate(1, 0.9)).toBeCloseTo(1 - MAX_NUDGE);
		expect(nudgedRate(1, -0.9)).toBeCloseTo(1 + MAX_NUDGE);
		expect(nudgedRate(2, -0.9)).toBeCloseTo(2.2);
	});
});

describe('decide: no media / not ready', () => {
	it('does nothing without media', () => {
		const d = decide(input({ playback: pb({ media: null }) }));
		expect(d.action).toEqual({ type: 'none' });
		expect(d.state).toBe('idle');
		expect(d.target).toBeNull();
	});
	it('does nothing until the player is ready', () => {
		const d = decide(input({ player: snap({ ready: false, paused: true }) }));
		expect(d.action).toEqual({ type: 'none' });
		expect(d.state).toBe('idle');
	});
});

describe('decide: in sync', () => {
	it('does nothing when drift < 0.05 s at the room rate', () => {
		const d = decide(input({ player: snap({ currentTime: 10.03 }) }));
		expect(d.action).toEqual({ type: 'none' });
		expect(d.state).toBe('in-sync');
		expect(d.drift).toBeCloseTo(0.03);
	});
	it('restores the room rate once drift < 0.05 s', () => {
		const d = decide(input({ player: snap({ currentTime: 10.01, rate: 1.04 }) }));
		expect(d.action).toEqual({ type: 'setRate', rate: 1 });
		expect(d.state).toBe('in-sync');
	});
	it('restores a non-1 room rate', () => {
		const d = decide(input({ playback: pb({ rate: 1.5 }), player: snap({ rate: 1 }) }));
		expect(d.action).toEqual({ type: 'setRate', rate: 1.5 });
	});
});

describe('decide: rate nudging (fine-rate adapters)', () => {
	it('slows down when ahead', () => {
		const d = decide(input({ player: snap({ currentTime: 10.2 }) }));
		expect(d.action.type).toBe('setRate');
		if (d.action.type === 'setRate') expect(d.action.rate).toBeCloseTo(0.9);
		expect(d.state).toBe('correcting');
	});
	it('speeds up when behind, proportionally', () => {
		const d = decide(input({ player: snap({ currentTime: 9.9 }) }));
		if (d.action.type !== 'setRate') throw new Error('expected setRate');
		expect(d.action.rate).toBeCloseTo(1.05);
	});
	it('nudges exactly from the 0.05 s threshold', () => {
		const d = decide(input({ player: snap({ currentTime: 10 - FINE_THRESHOLD }) }));
		expect(d.action.type).toBe('setRate');
	});
	it('nudges up to the hard threshold', () => {
		const d = decide(input({ player: snap({ currentTime: 10 - 0.99 }) }));
		expect(d.action).toEqual({ type: 'setRate', rate: 1 + MAX_NUDGE });
	});
	it('does not re-apply an equal rate', () => {
		const d = decide(input({ player: snap({ currentTime: 9.9, rate: 1.05 }) }));
		expect(d.action).toEqual({ type: 'none' });
		expect(d.state).toBe('correcting');
	});
	it('scales the nudge with the room rate', () => {
		const d = decide(
			input({ playback: pb({ rate: 2 }), player: snap({ currentTime: 9.5, rate: 2 }) })
		);
		if (d.action.type !== 'setRate') throw new Error('expected setRate');
		expect(d.action.rate).toBeCloseTo(2.2);
	});
});

describe('decide: coarse-rate adapters (YouTube)', () => {
	it('never nudges; tolerates drift below 1.5 s', () => {
		const d = decide(input({ capabilities: YT, player: snap({ currentTime: 11.2 }) }));
		expect(d.action).toEqual({ type: 'none' });
		expect(d.state).toBe('in-sync');
	});
	it('hard seeks above 1.5 s', () => {
		const d = decide(input({ capabilities: YT, player: snap({ currentTime: 11.6 }) }));
		expect(d.action).toEqual({ type: 'seek', to: 10, rate: 1 });
	});
	it('still restores the room rate', () => {
		const d = decide(input({ capabilities: YT, player: snap({ currentTime: 10.5, rate: 1.25 }) }));
		expect(d.action).toEqual({ type: 'setRate', rate: 1 });
	});
	it('settles a steady offset beyond the tolerance with one seek after a while', () => {
		// An embed that started 1.2 s late: below the hard threshold, but it would stay late.
		const late = (now: number, memory: EngineMemory) =>
			decide(
				input({
					capabilities: YT,
					now,
					serverNow: T0 + (now - 50_000),
					player: snap({ currentTime: 8.8 + (now - 50_000) / 1000 }),
					memory
				})
			);
		let d = late(50_000, initialMemory());
		expect(d.action).toEqual({ type: 'none' });
		d = late(50_000 + COARSE_SETTLE_MS - 500, d.memory);
		expect(d.action).toEqual({ type: 'none' });
		d = late(50_000 + COARSE_SETTLE_MS, d.memory);
		expect(d.action).toMatchObject({ type: 'seek', rate: 1 });
		expect(d.state).toBe('correcting');
	});
	it('leaves drift within the tolerance alone, however long', () => {
		let memory = initialMemory();
		for (let i = 0; i <= 10; i++) {
			const now = 50_000 + i * 1000;
			const d = decide(
				input({
					capabilities: YT,
					now,
					serverNow: T0 + i * 1000,
					player: snap({ currentTime: 10 + i - (COARSE_TOLERANCE - 0.1) }),
					memory
				})
			);
			expect(d.action).toEqual({ type: 'none' });
			memory = d.memory;
		}
	});
	it('restarts the settle timer after buffering', () => {
		let d = decide(input({ capabilities: YT, player: snap({ currentTime: 9 }) }));
		d = decide(
			input({
				capabilities: YT,
				player: snap({ currentTime: 9, buffering: true }),
				memory: d.memory
			})
		);
		expect(d.memory.offSince).toBeNull();
	});
	it('does not apply to fine-rate players (they nudge instead)', () => {
		const d = decide(
			input({
				now: 50_000 + COARSE_SETTLE_MS,
				player: snap({ currentTime: 9.2 }),
				memory: { ...initialMemory(), offSince: 50_000 }
			})
		);
		expect(d.action.type).toBe('setRate');
	});
});

describe('decide: coarse-rate start correction', () => {
	/**
	 * Replays a measured YouTube cold start: the room clock starts (position 0 at T0) while the
	 * embed is still loading; the player is ready at +0.4 s, buffers, and starts playing from 0
	 * when the room is at `startsAt` seconds.
	 */
	function coldStart(startsAt: number) {
		const room = pb({ position: 0, at: T0 });
		const at = (ms: number, player: Partial<PlayerSnapshot>, memory: EngineMemory) =>
			decide(
				input({
					playback: room,
					capabilities: YT,
					now: 50_000 + ms,
					serverNow: T0 + ms,
					player: snap({ currentTime: 0, ...player }),
					memory
				})
			);
		let d = at(400, { paused: true }, initialMemory());
		expect(d.action).toEqual({ type: 'play', rate: 1 });
		d = at(450, { buffering: true }, d.memory);
		expect(d.action).toEqual({ type: 'none' });
		const startMs = startsAt * 1000;
		return { first: at(startMs, { currentTime: 0.02 }, d.memory), at, startMs };
	}

	it('corrects an embed that starts 1.2 s late at once, not after the settle hold', () => {
		// Measured: A started 1.2 s late (below the 1.5 s hard threshold) and sat there for 3 s
		// while B (1.6 s late) was hard-seeked at once: 1.1–1.4 s between the two viewers.
		const { first } = coldStart(1.22);
		expect(first.action).toMatchObject({ type: 'seek', rate: 1 });
		expect((first.action as { to: number }).to).toBeCloseTo(1.22);
		expect(first.memory.startCheck).toBe(false);
		expect(first.memory.hardSeeks).toHaveLength(1);
	});

	it('treats a start beyond the hard threshold the same way (one seek)', () => {
		const { first } = coldStart(1.6);
		expect(first.action).toMatchObject({ type: 'seek', rate: 1 });
		expect(first.memory.hardSeeks).toHaveLength(1);
	});

	it('leaves a start within the tolerance alone and disarms', () => {
		const { first, at, startMs } = coldStart(0.4);
		expect(first.action).toEqual({ type: 'none' });
		expect(first.memory.startCheck).toBe(false);
		// Later steady playback within the tolerance: still nothing.
		const later = at(startMs + 2000, { currentTime: 2.02 }, first.memory);
		expect(later.action).toEqual({ type: 'none' });
	});

	it('lands with one correction: no landing re-seek within the coarse tolerance', () => {
		const { first, at, startMs } = coldStart(1.22);
		// The seek stalls ~0.4 s and keyframe snapping moves it: lands 0.45 s behind.
		let d = at(startMs + 10, { currentTime: 1.23, seeking: true }, first.memory);
		expect(d.action).toEqual({ type: 'none' });
		expect(d.memory.startCheck).toBe(false);
		d = at(startMs + 400, { currentTime: 1.23 }, d.memory);
		expect(d.action).toEqual({ type: 'none' });
		const judgedAt = startMs + 1000 + LEAD_MEASURE_DELAY_MS;
		const judged = at(judgedAt, { currentTime: judgedAt / 1000 - 0.45 }, d.memory);
		expect(judged.memory.measureLead).toBe(false);
		expect(judged.action).toEqual({ type: 'none' });
		expect(judged.memory.hardSeeks).toHaveLength(1);
	});

	it('still corrects a landing that is off by the coarse tolerance or more', () => {
		const { first, at, startMs } = coldStart(1.22);
		let d = at(startMs + 400, { currentTime: 1.23 }, first.memory);
		const judgedAt = startMs + 1000 + LEAD_MEASURE_DELAY_MS;
		d = at(judgedAt, { currentTime: judgedAt / 1000 - 0.6 }, d.memory);
		expect(d.action).toMatchObject({ type: 'seek' });
		expect(d.memory.landingCorrected).toBe(true);
		expect(d.memory.hardSeeks).toHaveLength(2);
	});

	it('waits for the seek guard instead of seeking twice in a row', () => {
		const memory: EngineMemory = {
			...initialMemory(),
			startCheck: true,
			lastHardSeekAt: 50_000 - SEEK_MIN_GAP_MS + 10
		};
		const d = decide(input({ capabilities: YT, memory, player: snap({ currentTime: 9 }) }));
		expect(d.action).toEqual({ type: 'none' });
		expect(d.memory.startCheck).toBe(true);
	});

	it('also corrects the offset a stall left behind', () => {
		let d = decide(
			input({ capabilities: YT, player: snap({ currentTime: 9.3, buffering: true }) })
		);
		expect(d.memory.startCheck).toBe(true);
		d = decide(
			input({
				capabilities: YT,
				now: 50_800,
				serverNow: T0 + 800,
				player: snap({ currentTime: 9.35 }),
				memory: d.memory
			})
		);
		expect(d.action).toMatchObject({ type: 'seek', rate: 1 });
	});

	it('is not armed by the player catching up with a hard seek', () => {
		const memory: EngineMemory = { ...initialMemory(), measureLead: true, lastHardSeekAt: 49_900 };
		const d = decide(
			input({ capabilities: YT, memory, player: snap({ currentTime: 10, buffering: true }) })
		);
		expect(d.memory.startCheck).toBe(false);
		const s = decide(
			input({ capabilities: YT, memory, player: snap({ currentTime: 10, seeking: true }) })
		);
		expect(s.memory.startCheck).toBe(false);
	});

	it('does not apply to fine-rate players', () => {
		const d = decide(input({ player: snap({ paused: true, currentTime: 9 }) }));
		expect(d.memory.startCheck).toBe(false);
		const b = decide(input({ player: snap({ buffering: true, currentTime: 9 }) }));
		expect(b.memory.startCheck).toBe(false);
	});
});

describe('decide: hard seeks and guards', () => {
	it('hard seeks above 1.0 s for HTML5', () => {
		const d = decide(input({ player: snap({ currentTime: 11.2 }) }));
		expect(d.action).toEqual({ type: 'seek', to: 10, rate: 1 });
		expect(d.memory.lastHardSeekAt).toBe(50_000);
		expect(d.memory.hardSeeks).toEqual([50_000]);
	});
	it('does not hard seek at exactly the threshold', () => {
		const d = decide(input({ player: snap({ currentTime: 11 }) }));
		expect(d.action.type).toBe('setRate');
	});
	it('waits for the cooldown when the player has not resumed', () => {
		const mem: EngineMemory = {
			...initialMemory(),
			lastHardSeekAt: 49_000,
			resumedSinceSeek: false
		};
		// Still seeking → buffering state, nothing to do.
		let d = decide(input({ memory: mem, player: snap({ currentTime: 12, seeking: true }) }));
		expect(d.action).toEqual({ type: 'none' });
		expect(d.state).toBe('buffering');
		// Hypothetical: not resumed, far off, within 2 s → no second seek.
		d = decide(
			input({
				memory: mem,
				now: 49_000 + SEEK_COOLDOWN_MS - 1,
				player: snap({ currentTime: 12, buffering: false })
			})
		);
		// The snapshot itself shows the player resumed (not seeking/buffering) → allowed.
		expect(d.action.type).toBe('seek');
	});
	it('blocks a second hard seek within the minimum gap even if resumed', () => {
		const mem: EngineMemory = { ...initialMemory(), lastHardSeekAt: 50_000 - SEEK_MIN_GAP_MS + 10 };
		const d = decide(input({ memory: mem, player: snap({ currentTime: 12 }) }));
		expect(d.action).toEqual({ type: 'none' });
		expect(d.state).toBe('correcting');
	});
	it('allows a hard seek after the 2 s cooldown regardless', () => {
		const mem: EngineMemory = {
			...initialMemory(),
			lastHardSeekAt: 50_000 - SEEK_COOLDOWN_MS,
			resumedSinceSeek: false
		};
		const d = decide(input({ memory: mem, player: snap({ currentTime: 12 }) }));
		expect(d.action.type).toBe('seek');
	});
	it('does nothing while buffering', () => {
		const d = decide(input({ player: snap({ currentTime: 3, buffering: true }) }));
		expect(d.action).toEqual({ type: 'none' });
		expect(d.state).toBe('buffering');
	});
	it('doubles the hard threshold after more than 3 hard seeks in 10 s', () => {
		let mem = initialMemory();
		let now = 100_000;
		for (let i = 0; i < 4; i++) {
			const d = decide(input({ memory: mem, now, player: snap({ currentTime: 12 }) }));
			expect(d.action.type).toBe('seek');
			mem = d.memory;
			now += SEEK_COOLDOWN_MS;
		}
		expect(mem.widenedUntil).toBe(now - SEEK_COOLDOWN_MS + WIDEN_FOR_MS);
		// 1.5 s off is now below the doubled threshold (2.0) → nudge instead of seek.
		mem = { ...mem, measureLead: false };
		const d = decide(input({ memory: mem, now, player: snap({ currentTime: 11.5 }) }));
		expect(d.hardThreshold).toBe(2 * HARD_THRESHOLD_HTML5);
		expect(d.action.type).toBe('setRate');
		// …until the widening expires.
		const later = decide(
			input({ memory: mem, now: mem.widenedUntil + 1, player: snap({ currentTime: 11.5 }) })
		);
		expect(later.hardThreshold).toBe(HARD_THRESHOLD_HTML5);
		expect(later.action.type).toBe('seek');
	});
	it('forgets hard seeks older than 10 s', () => {
		const mem: EngineMemory = { ...initialMemory(), hardSeeks: [1, 2, 3] };
		const d = decide(input({ memory: mem, player: snap({ currentTime: 12 }) }));
		expect(d.memory.hardSeeks).toEqual([50_000]);
		expect(d.memory.widenedUntil).toBe(0);
	});
	const afterSeek = (p: Partial<EngineMemory> = {}): EngineMemory => ({
		...initialMemory(),
		measureLead: true,
		resumedSinceSeek: true,
		lastHardSeekAt: 50_000 - LEAD_MEASURE_DELAY_MS,
		hardSeeks: [50_000 - LEAD_MEASURE_DELAY_MS],
		...p
	});

	it('learns a seek lead from the residual drift after a seek', () => {
		const d = decide(input({ memory: afterSeek(), player: snap({ currentTime: 9.85 }) }));
		expect(d.memory.seekLead).toBeCloseTo(0.075);
		expect(d.memory.measureLead).toBe(false);
		expect(d.action.type).toBe('setRate');
		const next = decide(
			input({ memory: d.memory, player: snap({ currentTime: 15 }), now: 60_000 })
		);
		expect(next.action).toEqual({ type: 'seek', to: 10.075, rate: 1 });
	});

	it('waits for steady playback before judging where a seek landed', () => {
		const mem = afterSeek({ lastHardSeekAt: 50_000 - LEAD_MEASURE_DELAY_MS + 1 });
		const d = decide(input({ memory: mem, player: snap({ currentTime: 9.6 }) }));
		expect(d.memory.measureLead).toBe(true);
		expect(d.action.type).toBe('setRate');
	});

	it('corrects a bad landing once with the learned lead', () => {
		const d = decide(input({ memory: afterSeek(), player: snap({ currentTime: 9.6 }) }));
		// Corrects with the full residual, but keeps the smoothed lead for later seeks.
		expect(d.action).toEqual({ type: 'seek', to: 10.4, rate: 1 });
		expect(d.memory.seekLead).toBeCloseTo(0.2);
		expect(d.memory.landingCorrected).toBe(true);
		expect(d.memory.hardSeeks).toHaveLength(2);
		// The correction landed badly too: nudge, don't seek again.
		const again = decide(
			input({
				memory: d.memory,
				now: 50_000 + LEAD_MEASURE_DELAY_MS,
				player: snap({ currentTime: 9.6 })
			})
		);
		expect(again.action.type).toBe('setRate');
		expect(again.memory.landingCorrected).toBe(false);
	});
});

describe('decide: should be playing, player paused', () => {
	it('plays', () => {
		const d = decide(input({ player: snap({ paused: true, currentTime: 10.2 }) }));
		expect(d.action).toEqual({ type: 'play', rate: 1 });
	});
	it('seeks first when far off', () => {
		const d = decide(input({ player: snap({ paused: true, currentTime: 0 }) }));
		expect(d.action).toEqual({ type: 'play', seekTo: 10, rate: 1 });
		expect(d.memory.lastHardSeekAt).toBe(50_000);
	});
	it('applies the room rate when starting', () => {
		const d = decide(input({ playback: pb({ rate: 1.25 }), player: snap({ paused: true }) }));
		expect(d.action).toEqual({ type: 'play', rate: 1.25 });
	});
	it('restarts an ended element when the room seeked back', () => {
		const d = decide(input({ player: snap({ paused: true, ended: true, currentTime: 100 }) }));
		expect(d.action).toEqual({ type: 'play', seekTo: 10, rate: 1 });
	});
});

describe('decide: should be paused', () => {
	const paused = pb({ playing: false, position: 42 });
	it('pauses a playing player without seeking when close', () => {
		const d = decide(input({ playback: paused, player: snap({ currentTime: 42.2 }) }));
		expect(d.action).toEqual({ type: 'pause', seekTo: undefined });
	});
	it('pauses and seeks when off by more than 0.3 s', () => {
		const d = decide(
			input({ playback: paused, player: snap({ currentTime: 42 + PAUSED_TOLERANCE + 0.01 }) })
		);
		expect(d.action).toEqual({ type: 'pause', seekTo: 42 });
	});
	it('seeks a paused player to the room position', () => {
		const d = decide(input({ playback: paused, player: snap({ paused: true, currentTime: 10 }) }));
		expect(d.action).toEqual({ type: 'seek', to: 42 });
	});
	it('does not re-seek while a seek is in progress', () => {
		const d = decide(
			input({ playback: paused, player: snap({ paused: true, seeking: true, currentTime: 10 }) })
		);
		expect(d.action).toEqual({ type: 'none' });
	});
	it('is in sync when paused at the position', () => {
		const d = decide(
			input({ playback: paused, player: snap({ paused: true, currentTime: 42.1 }) })
		);
		expect(d.action).toEqual({ type: 'none' });
		expect(d.state).toBe('in-sync');
	});
	it('pauses even while buffering', () => {
		const d = decide(
			input({ playback: paused, player: snap({ currentTime: 42, buffering: true }) })
		);
		expect(d.action.type).toBe('pause');
	});
	it('reports ended when parked at the end', () => {
		const d = decide(
			input({
				playback: pb({ playing: false, position: 100 }),
				player: snap({ paused: true, currentTime: 100 })
			})
		);
		expect(d.state).toBe('ended');
		expect(d.action).toEqual({ type: 'none' });
	});
});

describe('decide: start lead-in (future at)', () => {
	const lead = pb({ position: 0, at: T0 + 1500 });
	it('holds paused at 0 and wakes exactly when the target reaches 0', () => {
		const d = decide(input({ playback: lead, player: snap({ paused: true, currentTime: 0 }) }));
		expect(d.action).toEqual({ type: 'hold', wakeInMs: 1500, pause: false, seekTo: undefined });
		expect(d.state).toBe('holding');
	});
	it('pauses and rewinds a player that already started', () => {
		const d = decide(
			input({ playback: lead, serverNow: T0 + 1000, player: snap({ currentTime: 0.4 }) })
		);
		expect(d.action).toEqual({ type: 'hold', wakeInMs: 500, pause: true, seekTo: 0 });
	});
	it('wakes on wall-clock time regardless of the room rate', () => {
		const d = decide(
			input({ playback: { ...lead, rate: 2 }, player: snap({ paused: true, currentTime: 0 }) })
		);
		if (d.action.type !== 'hold') throw new Error('expected hold');
		expect(d.action.wakeInMs).toBe(1500);
	});
	it('plays once the target reaches 0', () => {
		const d = decide(
			input({
				playback: lead,
				serverNow: T0 + 1500,
				player: snap({ paused: true, currentTime: 0 })
			})
		);
		expect(d.action).toEqual({ type: 'play', rate: 1 });
	});
	it('does not hold a paused room with a future at', () => {
		const d = decide(
			input({
				playback: { ...lead, playing: false },
				player: snap({ paused: true, currentTime: 0 })
			})
		);
		expect(d.action).toEqual({ type: 'none' });
	});
});

describe('decide: end of media', () => {
	it('never restarts a finished element while the room is still "playing" at the end', () => {
		const p = pb({ position: 99.9 });
		const d = decide(
			input({
				playback: p,
				serverNow: T0 + 2000,
				player: snap({ paused: true, ended: true, currentTime: 100 })
			})
		);
		expect(d.action).toEqual({ type: 'none' });
		expect(d.state).toBe('ended');
	});
	it('lets the last fraction of a second run out instead of seeking', () => {
		const p = pb({ position: 100 - END_EPSILON / 2 });
		const d = decide(input({ playback: p, player: snap({ currentTime: 100 - END_EPSILON / 4 }) }));
		expect(d.action).toEqual({ type: 'none' });
		expect(d.state).toBe('ended');
	});
	it('uses the player duration when the media duration is unknown', () => {
		const p = pb({ media: { ...media, duration: null }, position: 49.95 });
		const d = decide(
			input({
				playback: p,
				serverNow: T0 + 5000,
				player: snap({ duration: 50, ended: true, paused: true, currentTime: 50 })
			})
		);
		expect(d.state).toBe('ended');
		expect(d.action).toEqual({ type: 'none' });
	});
});

describe('decide: memory is not mutated', () => {
	it('returns a fresh memory object', () => {
		const mem = initialMemory();
		const frozen = Object.freeze({ ...mem, hardSeeks: Object.freeze([]) as unknown as number[] });
		const d = decide(input({ memory: frozen, player: snap({ currentTime: 20 }) }));
		expect(d.memory).not.toBe(frozen);
		expect(frozen.lastHardSeekAt).toBeNull();
	});
});
