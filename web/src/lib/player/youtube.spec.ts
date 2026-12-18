import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Media } from '../api/types';
import {
	PLAYER_VARS,
	YouTubeAdapter,
	mapYouTubeError,
	nearestRate,
	parseYouTubeId,
	type YTPlayer
} from './youtube';

/** A fake IFrame API player; `fire` drives its events like the real embed would. */
function fakeYouTube() {
	const f = {
		opts: null as null | { playerVars?: Record<string, unknown>; events?: Record<string, unknown> },
		state: -1 as -1 | 0 | 1 | 2 | 3 | 5,
		time: 0,
		duration: 600,
		loaded: 0,
		live: false,
		/** What getVideoData() reports (the embed updates it some time after a cue). */
		data: {} as { video_id?: string; title?: string },
		rates: [2, 1, 0.5, 1.5, 0.25, 1.25, 0.75, 1.75],
		rate: 1,
		calls: [] as string[],
		player: null as unknown as YTPlayer
	};
	const iframe = { tabIndex: 0, title: '', setAttribute: vi.fn() };
	f.player = {
		playVideo: () => {
			f.calls.push('play');
			f.state = 1;
		},
		pauseVideo: () => {
			f.calls.push('pause');
			f.state = 2;
		},
		seekTo: (s: number) => {
			f.calls.push(`seek ${s}`);
			f.time = s;
		},
		cueVideoById: () => f.calls.push('cue'),
		getCurrentTime: () => f.time,
		getDuration: () => f.duration,
		getPlayerState: () => f.state,
		getPlaybackRate: () => f.rate,
		setPlaybackRate: (r: number) => {
			f.calls.push(`rate ${r}`);
			f.rate = r;
		},
		getAvailablePlaybackRates: () => f.rates,
		getVideoLoadedFraction: () => f.loaded,
		getIframe: () => iframe as unknown as HTMLIFrameElement,
		getVideoData: () => ({ isLive: f.live, ...f.data }),
		setVolume: () => {},
		getVolume: () => 100,
		mute: () => {},
		unMute: () => {},
		isMuted: () => false,
		destroy: () => {}
	};
	const fire = (name: string, data?: unknown) =>
		(f.opts?.events?.[name] as ((e: unknown) => void) | undefined)?.({ data, target: f.player });
	const YT = {
		Player: function (_el: unknown, opts: typeof f.opts) {
			f.opts = opts;
			return f.player;
		}
	};
	return { f, fire, YT, iframe };
}

const media = (url = 'https://www.youtube.com/watch?v=aqz-KE-bpKQ'): Media =>
	({ id: 'm1', source: 'youtube', url, ref: null }) as unknown as Media;

const host = () =>
	({ replaceChildren: () => {}, querySelector: () => null }) as unknown as HTMLElement;

describe('YouTubeAdapter', () => {
	let yt: ReturnType<typeof fakeYouTube>;

	beforeEach(() => {
		vi.useFakeTimers();
		yt = fakeYouTube();
		vi.stubGlobal('window', { YT: yt.YT });
		vi.stubGlobal('document', { createElement: () => ({}), hidden: false });
		vi.stubGlobal('location', { origin: 'http://sameframe.test' });
	});

	afterEach(() => {
		vi.useRealTimers();
		vi.unstubAllGlobals();
	});

	async function ready() {
		const a = new YouTubeAdapter(host());
		await a.load(media());
		yt.fire('onReady');
		return a;
	}

	it('creates the embed without YouTube controls, keyboard or fullscreen', async () => {
		await ready();
		expect(yt.f.opts?.playerVars).toMatchObject({
			controls: 0,
			disablekb: 1,
			fs: 0,
			rel: 0,
			iv_load_policy: 3,
			playsinline: 1,
			origin: 'http://sameframe.test'
		});
		expect(PLAYER_VARS.controls).toBe(0);
		// Out of the tab order.
		expect(yt.iframe.tabIndex).toBe(-1);
	});

	it('never turns player state changes into anything but "change"', async () => {
		const a = await ready();
		const seen: string[] = [];
		for (const e of ['change', 'ready', 'duration', 'ended', 'error', 'volume'] as const) {
			a.on(e, () => seen.push(e));
		}
		void a.play();
		// Something other than the adapter pauses and seeks the embed.
		yt.f.state = 2;
		yt.f.time = 42;
		yt.fire('onStateChange', 2);
		vi.advanceTimersByTime(2000);
		// Only state reports (the duration became known on the way); no other event exists.
		expect(seen.filter((e) => e !== 'change' && e !== 'duration')).toEqual([]);
		expect(seen).toContain('change');
		// No snap-back: the adapter issued nothing on its own.
		expect(yt.f.calls).toEqual(['play']);
	});

	it('native mode: YouTube’s controls, a focusable frame, intent read by the arbiter', async () => {
		vi.useRealTimers();
		vi.useFakeTimers({
			toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date', 'performance']
		});
		const intents: unknown[] = [];
		let playing = true;
		const a = new YouTubeAdapter(host(), {
			mode: 'native',
			roomPlaying: () => playing,
			onIntent: (i) => {
				intents.push(i);
				playing = i.type !== 'pause';
				return true;
			}
		});
		await a.load(media());
		yt.fire('onReady');
		expect(yt.f.opts?.playerVars).toMatchObject({ controls: 1, disablekb: 0, fs: 1 });
		expect(yt.iframe.tabIndex).toBe(0);
		expect(yt.iframe.setAttribute).not.toHaveBeenCalled();
		// Captions come from YouTube's own menu: no Sameframe toggle, no forcing them off.
		expect(a.captions()).toBeNull();
		// Our play, then the viewer clicks pause on the picture.
		void a.play();
		yt.fire('onStateChange', 1);
		vi.advanceTimersByTime(800);
		yt.f.state = 2;
		yt.fire('onStateChange', 2);
		expect(a.held()).toBe(true);
		a.pause();
		void a.play();
		expect(yt.f.calls).toEqual(['play']);
		vi.advanceTimersByTime(400);
		expect(intents).toEqual([{ type: 'pause', position: 0 }]);
		expect(a.held()).toBe(false);
		a.destroy();
	});

	it('reports a seek in flight until the API catches up, and does not repeat it', async () => {
		const a = await ready();
		// The embed takes its time: getCurrentTime() still reports the old position.
		yt.f.player.seekTo = (s: number) => yt.f.calls.push(`seek ${s}`);
		yt.f.time = 6.6;
		a.seek(190.4);
		a.seek(190.4);
		expect(yt.f.calls).toEqual(['seek 190.4']);
		expect(a.snapshot()).toMatchObject({ currentTime: 190.4, seeking: true });
		yt.f.time = 190.4;
		expect(a.snapshot()).toMatchObject({ currentTime: 190.4, seeking: false });
		// Landed: a new seek to the same spot goes through again.
		yt.f.time = 10;
		a.seek(190.4);
		expect(yt.f.calls).toEqual(['seek 190.4', 'seek 190.4']);
	});

	it('reports the loaded fraction as one buffered range from the start', async () => {
		const a = await ready();
		expect(a.buffered()).toEqual([]);
		yt.f.loaded = 0.25;
		expect(a.buffered()).toEqual([[0, 150]]);
	});

	it('offers YouTube’s own rates, ascending, and snaps the room rate to them', async () => {
		const a = await ready();
		expect(a.rates()).toEqual([0.25, 0.5, 0.75, 1, 1.25, 1.5, 1.75, 2]);
		yt.f.rates = [1];
		a.setRate(1.5);
		expect(yt.f.calls).not.toContain('rate 1.5');
		expect(nearestRate([0.5, 1, 2], 1.4)).toBe(1);
		expect(nearestRate([0.5, 1, 2], 1.6)).toBe(2);
	});

	it('detects live streams (no duration in the snapshot)', async () => {
		const a = await ready();
		expect(a.live()).toBe(false);
		expect(a.snapshot().duration).toBe(600);
		yt.f.live = true;
		expect(a.live()).toBe(true);
		expect(a.snapshot().duration).toBeNull();
	});

	it('reports a refused play() as blocked only when the player settled paused', async () => {
		const a = await ready();
		yt.f.player.playVideo = () => {
			yt.f.state = 2;
		};
		const r = a.play();
		vi.advanceTimersByTime(3000);
		expect(await r).toBe('blocked');
	});

	it('owns the captions choice: off by default, re-applied whenever the module loads', async () => {
		const a = await ready();
		expect(a.captions()).toBeNull();
		const set: unknown[] = [];
		yt.f.player.getOptions = () => ['captions'];
		yt.f.player.getOption = (_m: string, o: string) =>
			o === 'tracklist' ? [{ languageCode: 'en', kind: '' }] : { languageCode: 'en' };
		yt.f.player.setOption = (_m: string, _o: string, v: unknown) => set.push(v);
		yt.fire('onApiChange');
		// YouTube may have switched them on by itself: the viewer's "off" wins.
		expect(set).toEqual([{}]);
		expect(a.captions()).toEqual({ on: false });
		a.setCaptions(true);
		expect(set.at(-1)).toEqual({ languageCode: 'en' });
		expect(a.captions()).toEqual({ on: true });
		yt.fire('onApiChange');
		expect(set.at(-1)).toEqual({ languageCode: 'en' });
		a.setCaptions(false);
		expect(set.at(-1)).toEqual({});
	});

	it('reports a title only once the player’s video data is about the loaded video', async () => {
		const a = await ready();
		expect(a.title()).toBeNull(); // no video data yet
		yt.f.data = { video_id: 'aqz-KE-bpKQ', title: '  First film ' };
		expect(a.title()).toBe('First film');
		// The next video is cued on the same player: the embed still describes the first one.
		await a.load({ ...media('https://youtu.be/eRsGyueVLvQ'), id: 'm2' });
		expect(yt.f.calls).toContain('cue');
		expect(a.title()).toBeNull();
		yt.f.data = { video_id: 'eRsGyueVLvQ', title: 'Second film' };
		expect(a.title()).toBe('Second film');
	});

	it('keeps the error states', async () => {
		expect(mapYouTubeError(150).kind).toBe('embed_refused');
		expect(mapYouTubeError(101).kind).toBe('embed_refused');
		const a = new YouTubeAdapter(host());
		const errors: string[] = [];
		a.on('error', (e) => errors.push(e.kind));
		await a.load(media('https://example.com/not-youtube'));
		expect(errors).toEqual(['not_found']);
		expect(await a.play()).toBe('failed');
	});

	it('parses common URL shapes', () => {
		expect(parseYouTubeId('https://youtu.be/aqz-KE-bpKQ?t=3')).toBe('aqz-KE-bpKQ');
		expect(parseYouTubeId('https://www.youtube.com/shorts/aqz-KE-bpKQ')).toBe('aqz-KE-bpKQ');
		expect(parseYouTubeId('https://example.com/watch?v=aqz-KE-bpKQ')).toBeNull();
	});
});
