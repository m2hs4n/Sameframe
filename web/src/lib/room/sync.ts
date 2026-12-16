/**
 * Client sync engine — the PURE decision function (ARCHITECTURE §5.3).
 *
 * Given the room's authoritative `Playback`, the estimated server time and a snapshot of the
 * local player, decide the one corrective action to take now. No timers, no IO: the driver
 * (`driver.ts`) calls this every 500 ms and immediately on playback messages / player events,
 * executes the action on the adapter, and keeps the returned memory for the next call.
 *
 * | Situation                                          | Action                                 |
 * |----------------------------------------------------|----------------------------------------|
 * | should be playing, player paused                   | play (seek first when off by > hard)   |
 * | should be paused, player playing                   | pause, then seek to position if > 0.3 s|
 * | drift > hard threshold (1.0 s HTML5 / 1.5 s YT)    | hard seek to target                    |
 * | 0.05 s ≤ drift ≤ hard, adapter has fine rates      | nudge rate ±10 % proportional to drift |
 * | 0.5 s ≤ drift ≤ hard for 3 s, no fine rates (YT)   | one hard seek (settle correction)      |
 * | drift ≥ 0.5 s on (re)start, no fine rates (YT)     | one hard seek now (start correction)   |
 * | drift < 0.05 s                                     | restore the room rate                  |
 * | player is buffering                                | nothing; correct once it resumes       |
 * | target < 0 (start lead-in)                         | hold paused at 0, wake when target = 0 |
 *
 * Guards: after a hard seek no further hard seek until the player has resumed or 2 s have
 * passed. More than 3 hard seeks within 10 s doubles the hard threshold for 30 s.
 */
import type { Playback } from '../api/types';

/* ---------------------------------------------------------------------------------------- */
/* Constants                                                                                */
/* ---------------------------------------------------------------------------------------- */

export const HARD_THRESHOLD_HTML5 = 1.0;
export const HARD_THRESHOLD_YOUTUBE = 1.5;
/** Below this drift (s) the player is in sync and runs at the room rate. */
export const FINE_THRESHOLD = 0.05;
/** Maximum rate nudge (fraction of the room rate). */
export const MAX_NUDGE = 0.1;
/** Nudge per second of drift; saturates at MAX_NUDGE (0.2 s drift → ±10 %). */
export const NUDGE_GAIN = 0.5;
/** While paused, seek when the frame is further than this from the room position. */
export const PAUSED_TOLERANCE = 0.3;
/** After a hard seek: no new hard seek for this long unless the player has resumed. */
export const SEEK_COOLDOWN_MS = 2000;
/** …and never sooner than this, even if it reports resumed (state reports may lag). */
export const SEEK_MIN_GAP_MS = 300;
export const SEEK_LOOP_WINDOW_MS = 10_000;
export const SEEK_LOOP_COUNT = 3;
export const WIDEN_FOR_MS = 30_000;
/** Treat the media as finished this close to its duration. */
export const END_EPSILON = 0.25;
/** Upper bound for the learned seek lead (s). */
export const MAX_SEEK_LEAD = 1.0;
/** Judge where a hard seek landed only after this much steady playback (decoder warm-up). */
export const LEAD_MEASURE_DELAY_MS = 1000;
/**
 * If a hard seek landed further off than this, correct once more right away (with the learned
 * lead) instead of nudging for several seconds — part of the hard-seek procedure, not a new
 * threshold: it happens at most once per hard seek and counts towards the seek-loop guard.
 */
export const LANDING_TOLERANCE = 0.2;
/**
 * Players without fine rates (YouTube) can only be corrected by seeking. Below the hard
 * threshold they would otherwise keep any offset they start with (an embed that begins a
 * second late stays a second behind for the whole video), so a steady drift beyond this
 * tolerance, held for COARSE_SETTLE_MS of normal playback, gets one corrective hard seek.
 */
export const COARSE_TOLERANCE = 0.5;
export const COARSE_SETTLE_MS = 3000;
/*
 * The settle hold above exists so a transient wobble during steady playback is not chased.
 * An offset a coarse-rate player brings along when it STARTS (cold start slower than the
 * room's lead-in, resuming after a stall) is no wobble: it is the time the player sat still
 * while the room clock ran. Such a player is judged on its first steady tick and, if off by
 * COARSE_TOLERANCE or more, corrected with one hard seek right away (`startCheck`). Its seeks
 * also land with a noise of a few tenths of a second (post-seek stall, keyframe snapping), so
 * its landing correction uses COARSE_TOLERANCE as well: a tighter one only trades one landing
 * error for another (two seeks, same spread).
 */
/** Rates closer than this are considered equal (avoids redundant setRate calls). */
const RATE_EPSILON = 0.002;

/* ---------------------------------------------------------------------------------------- */
/* Types                                                                                    */
/* ---------------------------------------------------------------------------------------- */

export type SyncCapabilities = {
	/** The adapter can apply arbitrary playback rates (HTML5: yes, YouTube: no). */
	fineRate: boolean;
	/** Drift (s) above which a hard seek is used. */
	hardThreshold: number;
};

export type PlayerSnapshot = {
	/** Metadata known and the player accepts commands. */
	ready: boolean;
	currentTime: number;
	paused: boolean;
	/** Stalled while trying to play (waiting for data). */
	buffering: boolean;
	/** A seek is in progress. */
	seeking: boolean;
	/** Reached the end of the media. */
	ended: boolean;
	/** Seconds, if known. */
	duration: number | null;
	/** The rate currently applied to the player. */
	rate: number;
};

export type EngineMemory = {
	/** Local monotonic ms of the last hard seek, or null. */
	lastHardSeekAt: number | null;
	/** The player has resumed (not seeking / buffering) since the last hard seek. */
	resumedSinceSeek: boolean;
	/** Measure the residual drift on the next steady tick to learn the seek lead. */
	measureLead: boolean;
	/** Learned extra seconds to seek ahead so playback lands on target after the seek. */
	seekLead: number;
	/** The pending measurement follows a landing correction (never correct twice in a row). */
	landingCorrected: boolean;
	/** Local ms timestamps of recent hard seeks (≤ SEEK_LOOP_WINDOW_MS old). */
	hardSeeks: number[];
	/** Local ms until which the hard threshold is doubled. */
	widenedUntil: number;
	/** Local ms since a coarse-rate player has steadily been off by > COARSE_TOLERANCE. */
	offSince: number | null;
	/**
	 * A coarse-rate player was paused / stalled while the room played (and no hard seek is
	 * being judged): check its offset on the first steady tick (start correction).
	 */
	startCheck: boolean;
};

export type SyncAction =
	| { type: 'none' }
	| { type: 'play'; seekTo?: number; rate: number }
	| { type: 'pause'; seekTo?: number }
	| { type: 'seek'; to: number; rate?: number }
	| { type: 'setRate'; rate: number }
	/** Lead-in: keep the player paused at `seekTo ?? current`, call again in `wakeInMs`. */
	| { type: 'hold'; wakeInMs: number; pause: boolean; seekTo?: number };

export type SyncState =
	/** No media, or the player is not ready yet. */
	'idle' | 'holding' | 'buffering' | 'in-sync' | 'correcting' | 'ended';

export type SyncInput = {
	playback: Playback;
	/** Estimated server epoch ms. */
	serverNow: number;
	/** Local monotonic ms (guards and cooldowns). */
	now: number;
	player: PlayerSnapshot;
	capabilities: SyncCapabilities;
	memory: EngineMemory;
};

export type SyncDecision = {
	action: SyncAction;
	memory: EngineMemory;
	/** Where playback should be right now (s), clamped to [0, duration]; null without media. */
	target: number | null;
	/** player.currentTime - target (s); positive = ahead. Null when not meaningful. */
	drift: number | null;
	state: SyncState;
	/** The hard threshold in force (doubled while widened). */
	hardThreshold: number;
};

/** HTML5 seeks during playback typically land ~0.1 s late (decode after seek). */
export const INITIAL_SEEK_LEAD_HTML5 = 0.1;

export function initialMemory(seekLead = 0): EngineMemory {
	return {
		lastHardSeekAt: null,
		resumedSinceSeek: true,
		measureLead: false,
		seekLead,
		landingCorrected: false,
		hardSeeks: [],
		widenedUntil: 0,
		offSince: null,
		startCheck: false
	};
}

/* ---------------------------------------------------------------------------------------- */
/* Helpers                                                                                  */
/* ---------------------------------------------------------------------------------------- */

/** Unclamped room position at `serverNow` (negative during the start lead-in). */
export function rawTarget(p: Playback, serverNow: number): number {
	return p.playing ? p.position + ((serverNow - p.at) / 1000) * p.rate : p.position;
}

/** Room position clamped to [0, duration] (duration from the player when known). */
export function targetPosition(p: Playback, serverNow: number, duration?: number | null): number {
	const d = duration ?? p.media?.duration ?? null;
	const t = Math.max(0, rawTarget(p, serverNow));
	return d != null && d > 0 ? Math.min(t, d) : t;
}

const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

/** Rate for a given drift: proportional, saturating at ±MAX_NUDGE of the room rate. */
export function nudgedRate(roomRate: number, drift: number): number {
	return roomRate * (1 + clamp(-drift * NUDGE_GAIN, -MAX_NUDGE, MAX_NUDGE));
}

const sameRate = (a: number, b: number) => Math.abs(a - b) <= RATE_EPSILON;

/* ---------------------------------------------------------------------------------------- */
/* The decision function                                                                    */
/* ---------------------------------------------------------------------------------------- */

export function decide(input: SyncInput): SyncDecision {
	const { playback, serverNow, now, player, capabilities } = input;
	const mem: EngineMemory = {
		...input.memory,
		hardSeeks: input.memory.hardSeeks.filter((t) => now - t < SEEK_LOOP_WINDOW_MS)
	};
	const widened = now < mem.widenedUntil;
	const hard = capabilities.hardThreshold * (widened ? 2 : 1);
	const out = (
		action: SyncAction,
		state: SyncState,
		target: number | null,
		drift: number | null
	): SyncDecision => ({ action, memory: mem, target, drift, state, hardThreshold: hard });

	if (!playback.media) return out({ type: 'none' }, 'idle', null, null);
	if (!player.ready)
		return out({ type: 'none' }, 'idle', targetPosition(playback, serverNow), null);

	const duration = player.duration ?? playback.media.duration ?? null;
	const roomRate = playback.rate;
	const raw = rawTarget(playback, serverNow);
	const target = targetPosition(playback, serverNow, duration);
	const ct = player.currentTime;
	const drift = ct - target;

	// Resumption after a hard seek (enables the next hard seek before the 2 s cooldown).
	if (!player.seeking && !player.buffering) mem.resumedSinceSeek = true;

	/* ---- Start lead-in: hold paused at 0 until the shared clock reaches 0. ---------------- */
	if (playback.playing && raw < 0) {
		const wakeInMs = Math.max(0, (-raw / Math.max(roomRate, 0.01)) * 1000);
		const needsSeek = ct > FINE_THRESHOLD && !player.seeking;
		return out(
			{ type: 'hold', wakeInMs, pause: !player.paused, seekTo: needsSeek ? 0 : undefined },
			'holding',
			0,
			ct
		);
	}

	/* ---- Should be paused. ---------------------------------------------------------------- */
	if (!playback.playing) {
		const pos = target;
		const off = Math.abs(ct - pos) > PAUSED_TOLERANCE;
		if (!player.paused) {
			return out({ type: 'pause', seekTo: off ? pos : undefined }, 'correcting', pos, drift);
		}
		if (off && !player.seeking) {
			return out({ type: 'seek', to: pos }, 'correcting', pos, drift);
		}
		if (!sameRate(player.rate, roomRate)) {
			return out({ type: 'setRate', rate: roomRate }, 'in-sync', pos, drift);
		}
		const atEnd = duration != null && pos >= duration - END_EPSILON;
		return out({ type: 'none' }, atEnd ? 'ended' : off ? 'correcting' : 'in-sync', pos, drift);
	}

	/* ---- Should be playing. --------------------------------------------------------------- */
	const atEnd = duration != null && target >= duration - END_EPSILON;
	if (atEnd && (player.ended || ct >= duration - END_EPSILON)) {
		// Finished locally; the server advances or parks the room. Never restart it.
		return out({ type: 'none' }, 'ended', target, drift);
	}

	const canHardSeek =
		mem.lastHardSeekAt == null ||
		now - mem.lastHardSeekAt >= SEEK_COOLDOWN_MS ||
		(mem.resumedSinceSeek && now - mem.lastHardSeekAt >= SEEK_MIN_GAP_MS);

	const hardSeekTo = () => {
		const to = duration != null ? Math.min(target + mem.seekLead, duration) : target + mem.seekLead;
		mem.lastHardSeekAt = now;
		mem.resumedSinceSeek = false;
		mem.offSince = null;
		mem.startCheck = false;
		mem.measureLead = true;
		mem.hardSeeks = [...mem.hardSeeks, now];
		if (mem.hardSeeks.length > SEEK_LOOP_COUNT) mem.widenedUntil = now + WIDEN_FOR_MS;
		return to;
	};

	const coarseTolerance = COARSE_TOLERANCE * (widened ? 2 : 1);
	// A coarse-rate player that is not running while the room plays will (re)start off target.
	const armStartCheck = () => {
		if (!capabilities.fineRate && !mem.measureLead) mem.startCheck = true;
	};

	if (player.paused || player.ended) {
		armStartCheck();
		const far = Math.abs(drift) > hard || player.ended;
		if (far && !player.seeking && canHardSeek) {
			return out(
				{ type: 'play', seekTo: hardSeekTo(), rate: roomRate },
				'correcting',
				target,
				drift
			);
		}
		return out({ type: 'play', rate: roomRate }, 'correcting', target, drift);
	}

	if (player.buffering || player.seeking) {
		mem.offSince = null;
		if (!player.seeking) armStartCheck();
		return out({ type: 'none' }, 'buffering', target, drift);
	}

	// Steady playback after a hard seek: learn how far off seeks land, and fix a bad landing.
	if (
		mem.measureLead &&
		mem.resumedSinceSeek &&
		mem.lastHardSeekAt != null &&
		now - mem.lastHardSeekAt >= LEAD_MEASURE_DELAY_MS
	) {
		mem.measureLead = false;
		const wasCorrection = mem.landingCorrected;
		mem.landingCorrected = false;
		if (Math.abs(drift) < hard) {
			const learned = clamp(mem.seekLead - drift * 0.5, 0, MAX_SEEK_LEAD);
			const landingTolerance = capabilities.fineRate ? LANDING_TOLERANCE : coarseTolerance;
			if (!wasCorrection && Math.abs(drift) > landingTolerance) {
				// Correct with the full residual this once; keep the smoothed value afterwards.
				mem.seekLead = clamp(mem.seekLead - drift, 0, MAX_SEEK_LEAD);
				const to = hardSeekTo();
				mem.seekLead = learned;
				mem.landingCorrected = true;
				return out({ type: 'seek', to, rate: roomRate }, 'correcting', target, drift);
			}
			mem.seekLead = learned;
		}
	}

	const abs = Math.abs(drift);

	// First steady tick after a (re)start of a coarse-rate player: fix its offset now.
	if (mem.startCheck) {
		if (abs < coarseTolerance) mem.startCheck = false;
		else if (canHardSeek) {
			return out({ type: 'seek', to: hardSeekTo(), rate: roomRate }, 'correcting', target, drift);
		}
	}

	if (abs > hard) {
		if (!canHardSeek) return out({ type: 'none' }, 'correcting', target, drift);
		return out({ type: 'seek', to: hardSeekTo(), rate: roomRate }, 'correcting', target, drift);
	}

	// Coarse-rate players: settle a persistent offset with one seek (see COARSE_TOLERANCE).
	if (!capabilities.fineRate) {
		if (abs >= coarseTolerance) {
			mem.offSince ??= now;
			if (now - mem.offSince >= COARSE_SETTLE_MS && canHardSeek) {
				return out({ type: 'seek', to: hardSeekTo(), rate: roomRate }, 'correcting', target, drift);
			}
		} else {
			mem.offSince = null;
		}
	}

	if (abs >= FINE_THRESHOLD) {
		if (capabilities.fineRate) {
			const rate = nudgedRate(roomRate, drift);
			if (!sameRate(player.rate, rate)) {
				return out({ type: 'setRate', rate }, 'correcting', target, drift);
			}
			return out({ type: 'none' }, 'correcting', target, drift);
		}
		// Coarse-rate players (YouTube) tolerate drift up to the hard threshold.
		if (!sameRate(player.rate, roomRate)) {
			return out({ type: 'setRate', rate: roomRate }, 'in-sync', target, drift);
		}
		return out({ type: 'none' }, 'in-sync', target, drift);
	}

	if (!sameRate(player.rate, roomRate)) {
		return out({ type: 'setRate', rate: roomRate }, 'in-sync', target, drift);
	}
	return out({ type: 'none' }, 'in-sync', target, drift);
}
