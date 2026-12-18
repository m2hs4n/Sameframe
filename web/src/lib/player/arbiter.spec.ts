import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
	ARM_MS,
	DECISION_MS,
	SEEK_DECISION_MAX_MS,
	INTENT_HOLD_MS,
	VISIBLE_GRACE_MS,
	YouTubeArbiter,
	type ArbiterPlayer,
	type YTState,
	type YouTubeIntent
} from './arbiter';

/*
 * Fixtures: state / time sequences the real YouTube embed (native controls, Chrome, Dec 2026)
 * reported for real mouse and keyboard input, as [ms after the previous step, state, time].
 * Recorded with onStateChange plus a 50 ms getCurrentTime() / getPlaybackRate() poll.
 */
type Step = [ms: number, state: YTState, time: number];

const REC = {
	/** A click on the picture or the play/pause button while playing. */
	clickPause: [[0, 2, 19.237]] as Step[],
	/** Resuming (click, play button, `k`, space): always through BUFFERING. */
	resume: [
		[0, 3, 19.332],
		[257, 1, 19.513]
	] as Step[],
	/** Pause then play again quickly (two clicks ~150 ms apart). */
	pauseResumeFast: [
		[0, 2, 27.406],
		[184, 3, 27.482],
		[265, 1, 27.673]
	] as Step[],
	/** → (or `l`) while playing: PAUSED already at the new time, then BUFFERING. */
	keySeekForward: [
		[0, 2, 21.888],
		[11, 3, 21.888],
		[880, 1, 21.94]
	] as Step[],
	/** ← while playing: PAUSED twice, 528 ms apart, before PLAYING. */
	keySeekBack: [
		[0, 2, 14.081],
		[2, 3, 14.081],
		[528, 2, 14.081],
		[58, 3, 14.059],
		[301, 1, 14.241]
	] as Step[],
	/** A click on the seek bar while playing (a drag reports exactly the same, at the release). */
	seekBarClick: [
		[0, 3, 19.038],
		[364, 1, 19.217]
	] as Step[],
	/** YouTube's "fast forward 10 s" control. */
	forward10: [
		[0, 3, 35.566],
		[3, 1, 35.573]
	] as Step[],
	/** Quality changed in the gear menu: a rebuffer, no jump. */
	quality: [
		[0, 3, 17.293],
		[931, 1, 17.562]
	] as Step[],
	/** Ten clicks on the picture ~130 ms apart (several land while it still buffers). */
	rapid: [
		[0, 2, 10.443],
		[147, 3, 10.517],
		[250, 1, 10.696],
		[16, 2, 10.706],
		[139, 3, 10.795],
		[252, 1, 10.97],
		[13, 2, 10.98],
		[149, 3, 11.078],
		[258, 1, 11.262],
		[22, 2, 11.269]
	] as Step[],
	/** Our `pauseVideo()`. */
	apiPause: [[40, 2, 4.311]] as Step[],
	/** Our `playVideo()`. */
	apiPlay: [
		[30, 3, 4.395],
		[257, 1, 4.569]
	] as Step[],
	/** Our `seekTo()` while playing. */
	apiSeekPlaying: [
		[25, 3, 16.836],
		[288, 1, 17.015]
	] as Step[],
	/** Our `seekTo(10)` on a cued video: it starts playing by itself, 1.3 s later. */
	apiSeekCued: [
		[10, -1, 10],
		[9, 3, 10],
		[0, -1, 10],
		[1186, 3, 10.001],
		[76, 1, 10.026]
	] as Step[]
};

/** A fake embed: time runs while PLAYING; commands are recorded, not applied. */
function fakePlayer() {
	const f = {
		state: 1 as YTState,
		base: 0,
		baseAt: 0,
		rate: 1,
		calls: [] as string[],
		player: null as unknown as ArbiterPlayer
	};
	const time = () => (f.state === 1 ? f.base + ((Date.now() - f.baseAt) / 1000) * f.rate : f.base);
	const set = (state: YTState, t = time()) => {
		f.state = state;
		f.base = t;
		f.baseAt = Date.now();
	};
	f.player = {
		playVideo: () => f.calls.push('play'),
		pauseVideo: () => f.calls.push('pause'),
		seekTo: (s: number) => f.calls.push(`seek ${s}`),
		setPlaybackRate: (r: number) => f.calls.push(`rate ${r}`),
		getPlayerState: () => f.state,
		getCurrentTime: () => time(),
		getPlaybackRate: () => f.rate
	};
	return { f, set, time };
}

describe('YouTubeArbiter', () => {
	let yt: ReturnType<typeof fakePlayer>;
	let room: { playing: boolean; control: boolean; frozen?: boolean };
	let intents: YouTubeIntent[];
	let releases: number;
	let hidden: boolean;
	let arb: YouTubeArbiter;
	let poll: ReturnType<typeof setInterval>;

	/** The adapter: onStateChange and a 100 ms poll both sample. */
	function make(detect = true) {
		arb = new YouTubeArbiter({
			detect,
			roomPlaying: () => room.playing,
			onIntent: (i) => {
				intents.push(i);
				if (!room.control) return false;
				if (room.frozen) return true;
				if (i.type === 'play') room.playing = true;
				if (i.type === 'pause') room.playing = false;
				return true;
			},
			onRelease: () => releases++,
			now: () => Date.now(),
			hidden: () => hidden
		});
		arb.attach(yt.f.player);
		poll = setInterval(() => arb.sample(), 100);
	}

	/** Plays a recorded sequence: each step is reported as a state change event. */
	function play(steps: Step[]) {
		for (const [ms, s, t] of steps) {
			vi.advanceTimersByTime(ms);
			yt.set(s, t);
			arb.sample();
		}
	}

	/** A fresh load that settles in the room state; the player is at `t` when it returns. */
	function settle(state: YTState, t: number, playing: boolean) {
		room.playing = playing;
		arb.attach(yt.f.player);
		yt.set(state, state === 1 ? t - (ARM_MS + 200) / 1000 : t);
		arb.sample();
		vi.advanceTimersByTime(ARM_MS + 200);
	}

	beforeEach(() => {
		vi.useFakeTimers();
		yt = fakePlayer();
		room = { playing: true, control: true };
		intents = [];
		releases = 0;
		hidden = false;
	});

	afterEach(() => {
		clearInterval(poll);
		vi.useRealTimers();
	});

	it('reads a click on the picture as a pause, only after the decision window', () => {
		make();
		settle(1, 19.2, true);
		play(REC.clickPause);
		// Deciding: the engine must not touch the player (this is the original bug).
		expect(arb.held()).toBe(true);
		expect(arb.play()).toBe(false);
		arb.seek(40);
		expect(yt.f.calls).toEqual([]);
		vi.advanceTimersByTime(DECISION_MS - 50);
		expect(intents).toEqual([]);
		vi.advanceTimersByTime(100);
		expect(intents).toEqual([{ type: 'pause', position: 19.237 }]);
		// The room took it optimistically: the engine may run again, and the player stays paused.
		expect(arb.held()).toBe(false);
		vi.advanceTimersByTime(5000);
		expect(intents).toHaveLength(1);
		expect(yt.f.calls).toEqual([]);
	});

	it('reads a resume in a paused room as play, at PLAYING (BUFFERING alone is nothing)', () => {
		make();
		settle(2, 19.33, false);
		play(REC.resume.slice(0, 1));
		vi.advanceTimersByTime(200);
		expect(intents).toEqual([]);
		play(REC.resume.slice(1));
		expect(intents).toEqual([{ type: 'play', position: 19.513 }]);
		expect(arb.wantPlaying).toBe(true);
	});

	it('ignores a pause and resume within the window', () => {
		make();
		settle(1, 27.4, true);
		play(REC.pauseResumeFast);
		vi.advanceTimersByTime(3000);
		expect(intents).toEqual([]);
		expect(arb.held()).toBe(false);
		expect(releases).toBeGreaterThan(0);
	});

	it('reads a key seek (PAUSED at the new time) as one seek, never a pause', () => {
		make();
		settle(1, 11.9, true);
		play(REC.keySeekForward.slice(0, 2));
		// Loading the new spot: the engine stays off, nothing is sent yet.
		expect(arb.held()).toBe(true);
		expect(intents).toEqual([]);
		play(REC.keySeekForward.slice(2));
		vi.advanceTimersByTime(2000);
		// Sent once it plays, from where it plays: the room clock starts with this embed.
		expect(intents).toEqual([{ type: 'seek', position: 21.94 }]);

		intents = [];
		settle(1, 16, true);
		play(REC.keySeekBack);
		vi.advanceTimersByTime(2000);
		// The second, short PAUSED (same time) is no pause.
		expect(intents).toEqual([{ type: 'seek', position: 14.241 }]);
		expect(room.playing).toBe(true);
	});

	it('reads a click or drag on the seek bar while playing as one seek', () => {
		make();
		settle(1, 6.1, true);
		play(REC.seekBarClick.slice(0, 1));
		expect(arb.held()).toBe(true);
		arb.seek(6.5);
		expect(yt.f.calls).toEqual([]);
		play(REC.seekBarClick.slice(1));
		vi.advanceTimersByTime(2000);
		expect(intents).toEqual([{ type: 'seek', position: 19.217 }]);
		intents = [];
		play(REC.forward10);
		vi.advanceTimersByTime(1000);
		expect(intents).toEqual([{ type: 'seek', position: 35.573 }]);
	});

	it('sends a seek that is still loading after SEEK_DECISION_MAX_MS from where it is', () => {
		make();
		settle(1, 6.1, true);
		play(REC.seekBarClick.slice(0, 1));
		vi.advanceTimersByTime(SEEK_DECISION_MAX_MS + 100);
		expect(intents).toEqual([{ type: 'seek', position: 19.038 }]);
		expect(arb.held()).toBe(false);
	});

	it('reads pause, then a move while paused, as a pause there', () => {
		make();
		settle(1, 19.2, true);
		play(REC.clickPause);
		play([[100, 2, 30]]);
		vi.advanceTimersByTime(DECISION_MS + 50);
		expect(intents).toEqual([{ type: 'pause', position: 30 }]);
	});

	it('reads a seek while paused (only the time moves) as a seek; the room stays paused', () => {
		make();
		settle(2, 7.724, false);
		yt.set(2, 19.038); // no state event: only the poll sees it
		vi.advanceTimersByTime(150);
		expect(intents).toEqual([{ type: 'seek', position: 19.038 }]);
		expect(room.playing).toBe(false);
		// Then pressing play there: play from the new spot.
		play(REC.resume.map(([ms, s, t]) => [ms, s, t - 0.3] as Step));
		expect(intents.at(-1)).toEqual({ type: 'play', position: 19.213 });
	});

	it('reads a speed change from the gear menu as rate; ours are not', () => {
		make();
		settle(1, 10, true);
		yt.f.rate = 1.5;
		arb.sample();
		expect(intents).toEqual([{ type: 'rate', rate: 1.5 }]);
		intents = [];
		arb.setRate(1);
		expect(yt.f.calls).toEqual(['rate 1']);
		yt.f.rate = 1;
		arb.sample();
		vi.advanceTimersByTime(1000);
		expect(intents).toEqual([]);
	});

	it('never reads quality changes, stalls, ENDED or our own commands as intent', () => {
		make();
		settle(1, 17, true);
		play(REC.quality);
		// A long stall, then playback resumes on its own.
		play([
			[2000, 3, 20],
			[4000, 1, 20.01]
		]);
		play([[2000, 0, 634]]);
		vi.advanceTimersByTime(1000);
		expect(intents).toEqual([]);

		settle(1, 4, true);
		arb.pause();
		play(REC.apiPause);
		room.playing = false;
		vi.advanceTimersByTime(1000);
		expect(arb.play()).toBe(true);
		room.playing = true;
		play(REC.apiPlay);
		arb.seek(16.8);
		play(REC.apiSeekPlaying);
		vi.advanceTimersByTime(2000);
		room.playing = false;
		arb.pause();
		play(REC.apiPause.map(([ms, s]) => [ms, s, yt.time()] as Step));
		arb.seek(20); // while paused: the time just moves
		yt.set(2, 20);
		vi.advanceTimersByTime(1000);
		expect(intents).toEqual([]);
		expect(yt.f.calls).toEqual(['pause', 'play', 'seek 16.8', 'pause', 'seek 20']);
	});

	it('expects a seek on a cued video to start playback by itself', () => {
		make();
		settle(5, 0, false);
		arb.seek(10);
		play(REC.apiSeekCued);
		vi.advanceTimersByTime(500);
		expect(intents).toEqual([]);
		// The engine pauses it again (ours).
		arb.pause();
		play([[40, 2, 10.5]]);
		vi.advanceTimersByTime(1000);
		expect(intents).toEqual([]);
	});

	it('reads nothing before the player first settled in the room state after a load', () => {
		make();
		room.playing = true;
		play([
			[0, -1, 0],
			[10, 3, 0],
			[300, 2, 0.4]
		]);
		vi.advanceTimersByTime(2000);
		expect(intents).toEqual([]);
		// Settled playing for ARM_MS: from now on a pause counts.
		play([[0, 1, 0.4]]);
		vi.advanceTimersByTime(ARM_MS + 100);
		play(REC.clickPause.map(([ms, s]) => [ms, s, yt.time()] as Step));
		vi.advanceTimersByTime(DECISION_MS + 50);
		expect(intents.map((i) => i.type)).toEqual(['pause']);
	});

	it('reads nothing while a seek of ours is pending', () => {
		make();
		settle(1, 10, true);
		arb.seek(30);
		// The embed still reports the old time; meanwhile a PAUSED arrives.
		play([[50, 2, 10.1]]);
		vi.advanceTimersByTime(1000);
		expect(intents).toEqual([]);
		expect(arb.held()).toBe(false);
	});

	it('reads nothing in a hidden tab, nor right after it shows again', () => {
		make();
		settle(1, 10, true);
		hidden = true;
		play([[100, 2, 10.1]]);
		play([[2000, 1, 30]]);
		hidden = false;
		play([[100, 1, 31]]);
		vi.advanceTimersByTime(VISIBLE_GRACE_MS - 200);
		expect(intents).toEqual([]);
	});

	it('without control: reports, releases the engine at once and holds nothing', () => {
		room.control = false;
		make();
		settle(1, 19.2, true);
		play(REC.clickPause);
		vi.advanceTimersByTime(DECISION_MS + 50);
		expect(intents).toEqual([{ type: 'pause', position: 19.237 }]);
		expect(room.playing).toBe(true);
		// The engine puts the player back right away.
		expect(arb.held()).toBe(false);
		expect(arb.play()).toBe(true);
		expect(yt.f.calls).toEqual(['play']);
		play(REC.apiPlay.map(([ms, s]) => [ms, s, 19.3] as Step));
		vi.advanceTimersByTime(2000);
		expect(intents).toHaveLength(1);
	});

	it('holds the engine after an accepted intent until the room agrees, at most a second', () => {
		make();
		settle(1, 19.2, true);
		// The store accepted the pause but its state has not shown it yet.
		room.frozen = true;
		play(REC.clickPause);
		vi.advanceTimersByTime(DECISION_MS + 50);
		expect(intents).toHaveLength(1);
		expect(arb.held()).toBe(true);
		arb.pause();
		expect(yt.f.calls).toEqual([]);
		vi.advanceTimersByTime(INTENT_HOLD_MS);
		expect(arb.held()).toBe(false);
	});

	it('does not pause a room someone else paused during the window', () => {
		make();
		settle(1, 19.2, true);
		play(REC.clickPause);
		room.playing = false; // a remote pause arrived
		vi.advanceTimersByTime(DECISION_MS + 50);
		expect(intents).toEqual([]);
	});

	it('ends rapid toggling in a consistent state', () => {
		make();
		settle(1, 10.44, true);
		play(REC.rapid);
		vi.advanceTimersByTime(2000);
		// The embed ended paused; so does the room, with one pause per settled pause.
		expect(room.playing).toBe(false);
		expect(intents.at(-1)).toMatchObject({ type: 'pause' });
		expect(intents.length).toBeLessThanOrEqual(5);
	});

	it('is a plain relay with detection off (Sameframe controls)', () => {
		make(false);
		settle(1, 19.2, true);
		play(REC.clickPause);
		vi.advanceTimersByTime(2000);
		expect(intents).toEqual([]);
		expect(arb.held()).toBe(false);
		expect(arb.play()).toBe(true);
	});
});
