/**
 * YouTube adapter (IFrame Player API). The embed runs WITHOUT its own controls under a
 * transparent shield (Player.svelte), so it never receives pointer or keyboard input: like the
 * HTML5 adapter it is a plain player driven by the sync engine, and user intent only ever comes
 * from Matinee's control bar, shortcuts and Media Session (ARCHITECTURE §5.4). The API script is
 * loaded lazily, once, the first time a room plays a YouTube video.
 */
import type { Media } from '../api/types';
import { HARD_THRESHOLD_YOUTUBE, type PlayerSnapshot, type SyncCapabilities } from '../room/sync';
import { localNow } from '../room/clock';
import { Emitter, type PlayResult, type PlayerAdapter, type PlayerError } from './adapter';

/* ---- Minimal typings for the parts of the IFrame API we use. ---------------------------- */

type YTPlayerState = -1 | 0 | 1 | 2 | 3 | 5;

export type YTCaptionTrack = { languageCode: string; displayName?: string; kind?: string };

export interface YTPlayer {
	playVideo(): void;
	pauseVideo(): void;
	seekTo(seconds: number, allowSeekAhead: boolean): void;
	cueVideoById(opts: { videoId: string; startSeconds?: number }): void;
	getCurrentTime(): number;
	getDuration(): number;
	getPlayerState(): YTPlayerState;
	getPlaybackRate(): number;
	setPlaybackRate(rate: number): void;
	getAvailablePlaybackRates(): number[];
	getVideoLoadedFraction(): number;
	getIframe(): HTMLIFrameElement;
	setVolume(v: number): void;
	getVolume(): number;
	mute(): void;
	unMute(): void;
	isMuted(): boolean;
	destroy(): void;
	/** Undocumented but long-standing: `isLive` for live streams. */
	getVideoData?(): { isLive?: boolean; video_id?: string; title?: string };
	/** Module options (captions); undocumented beyond "captions". */
	getOptions?(module?: string): string[];
	getOption?(module: string, option: string): unknown;
	setOption?(module: string, option: string, value: unknown): void;
	loadModule?(module: string): void;
	unloadModule?(module: string): void;
}

type YTNamespace = {
	Player: new (
		el: HTMLElement,
		opts: {
			videoId?: string;
			width?: string | number;
			height?: string | number;
			playerVars?: Record<string, string | number>;
			events?: {
				onReady?: (e: { target: YTPlayer }) => void;
				onStateChange?: (e: { data: YTPlayerState }) => void;
				onError?: (e: { data: number }) => void;
				onPlaybackRateChange?: (e: { data: number }) => void;
				onApiChange?: () => void;
			};
		}
	) => YTPlayer;
};

declare global {
	interface Window {
		YT?: YTNamespace;
		onYouTubeIframeAPIReady?: () => void;
	}
}

const API_SRC = 'https://www.youtube.com/iframe_api';
let apiPromise: Promise<YTNamespace> | null = null;

/** Loads the IFrame API script once. */
export function loadYouTubeApi(): Promise<YTNamespace> {
	if (window.YT?.Player) return Promise.resolve(window.YT);
	apiPromise ??= new Promise<YTNamespace>((resolve, reject) => {
		const prev = window.onYouTubeIframeAPIReady;
		window.onYouTubeIframeAPIReady = () => {
			prev?.();
			if (window.YT) resolve(window.YT);
		};
		const s = document.createElement('script');
		s.src = API_SRC;
		s.async = true;
		s.onerror = () => {
			apiPromise = null;
			s.remove();
			reject(new Error('Could not load the YouTube player.'));
		};
		document.head.appendChild(s);
	});
	return apiPromise;
}

const S = { UNSTARTED: -1, ENDED: 0, PLAYING: 1, PAUSED: 2, BUFFERING: 3, CUED: 5 } as const;

/** How often the adapter looks for state the IFrame API reports without an event. */
const POLL_MS = 500;
/**
 * After `seekTo` the API keeps reporting the old time until the embed has loaded the new
 * position (seconds while paused). Until then the snapshot reports the seek target as `seeking`,
 * so the sync engine neither re-seeks every tick (which keeps the embed from ever loading) nor
 * mistakes the stale time for drift.
 */
const SEEK_SETTLE_MS = 8000;
const SEEK_LANDED = 0.5;

/**
 * Player parameters: no YouTube UI at all (Matinee draws the controls), no keyboard handling,
 * no fullscreen button, no annotations, related videos from the same channel only.
 */
export const PLAYER_VARS = {
	controls: 0,
	disablekb: 1,
	fs: 0,
	modestbranding: 1,
	rel: 0,
	iv_load_policy: 3,
	playsinline: 1,
	autoplay: 0,
	enablejsapi: 1
} as const;

export class YouTubeAdapter implements PlayerAdapter {
	readonly kind = 'youtube' as const;
	readonly capabilities: SyncCapabilities = {
		fineRate: false,
		hardThreshold: HARD_THRESHOLD_YOUTUBE
	};

	#host: HTMLElement;
	#player: YTPlayer | null = null;
	#ready = false;
	#events = new Emitter();
	#poll: ReturnType<typeof setInterval> | null = null;
	#destroyed = false;
	/** What we last asked for (YouTube reports BUFFERING both while playing and seeking paused). */
	#wantPlaying = false;
	#lastState: YTPlayerState = S.UNSTARTED;
	#duration: number | null = null;
	#volume = 1;
	#muted = false;
	/** The player reported an error for the current video (101/150, …): don't try to play. */
	#failed = false;
	/** The viewer's captions choice (local, survives video changes). */
	#captionsOn = false;
	#captionTracks: YTCaptionTrack[] = [];
	#pendingSeek: { to: number; at: number } | null = null;
	/** The video currently loaded (cued) — the player's video data may still describe the last one. */
	#videoId: string | null = null;

	constructor(host: HTMLElement) {
		this.#host = host;
	}

	async load(media: Media): Promise<void> {
		this.#duration = null;
		this.#wantPlaying = false;
		this.#failed = false;
		this.#captionTracks = [];
		this.#pendingSeek = null;
		const videoId = media.ref ?? parseYouTubeId(media.url);
		this.#videoId = videoId;
		if (!videoId) {
			this.#failed = true;
			this.#events.emit('error', { kind: 'not_found', message: 'Not a valid YouTube link.' });
			return;
		}
		if (this.#player && this.#ready) {
			this.#player.cueVideoById({ videoId });
			return;
		}
		let YT: YTNamespace;
		try {
			YT = await loadYouTubeApi();
		} catch (e) {
			this.#events.emit('error', { kind: 'network', message: (e as Error).message });
			return;
		}
		if (this.#destroyed) return;
		const mount = document.createElement('div');
		this.#host.replaceChildren(mount);
		this.#player = new YT.Player(mount, {
			videoId,
			width: '100%',
			height: '100%',
			playerVars: { ...PLAYER_VARS, origin: location.origin },
			events: {
				onReady: () => {
					if (this.#destroyed) return;
					this.#ready = true;
					this.#lockIframe();
					this.#applyVolume();
					this.#startPolling();
					this.#events.emit('ready');
					this.#events.emit('change');
				},
				onStateChange: (e) => {
					this.#lastState = e.data;
					if (e.data === S.ENDED) this.#events.emit('ended');
					if (e.data === S.PLAYING) {
						this.#checkDuration();
						// The captions module sometimes reports its tracks only once playback runs.
						if (!this.#captionTracks.length) this.#refreshCaptions();
					}
					this.#events.emit('change');
				},
				onError: (e) => {
					this.#failed = true;
					this.#events.emit('error', mapYouTubeError(e.data));
				},
				onPlaybackRateChange: () => this.#events.emit('change'),
				// The captions module loads (or unloads) per video.
				onApiChange: () => this.#refreshCaptions()
			}
		});
		this.#lockIframe();
	}

	play(): Promise<PlayResult> {
		const p = this.#player;
		if (!p || !this.#ready || this.#failed) return Promise.resolve('failed');
		this.#wantPlaying = true;
		p.playVideo();
		// The IFrame API has no promise; an autoplay refusal leaves the player paused.
		return new Promise((resolve) => {
			const started = Date.now();
			const check = () => {
				if (this.#destroyed || !this.#wantPlaying || this.#failed) return resolve('failed');
				const s = p.getPlayerState();
				if (s === S.PLAYING) return resolve('ok');
				if (Date.now() - started > 2500) {
					// Only a player that settled in PAUSED refused to start. One that is still
					// loading (unstarted / cued / buffering) is not "blocked": no muted retry, no
					// "Join playback" prompt; the driver simply tries again later.
					if (s === S.BUFFERING) return resolve('ok');
					return resolve(s === S.PAUSED && !document.hidden ? 'blocked' : 'failed');
				}
				setTimeout(check, 100);
			};
			setTimeout(check, 100);
		});
	}

	pause() {
		this.#wantPlaying = false;
		const p = this.#player;
		if (!p || !this.#ready) return;
		const s = p.getPlayerState();
		if (s === S.PAUSED || s === S.CUED || s === S.UNSTARTED || s === S.ENDED) return;
		p.pauseVideo();
	}

	seek(seconds: number) {
		if (!this.#player || !this.#ready) return;
		const to = Math.max(0, seconds);
		const pending = this.#seekInFlight();
		// The same seek again (the engine re-checking before the embed caught up): let it land.
		if (pending && Math.abs(pending.to - to) < 0.3) return;
		this.#pendingSeek = { to, at: localNow() };
		this.#player.seekTo(to, true);
	}

	/** The last seek, while the API still reports a time away from it. */
	#seekInFlight(): { to: number; at: number } | null {
		const ps = this.#pendingSeek;
		if (!ps) return null;
		const t = this.#player?.getCurrentTime() ?? 0;
		if (Math.abs(t - ps.to) <= SEEK_LANDED || localNow() - ps.at > SEEK_SETTLE_MS) {
			this.#pendingSeek = null;
			return null;
		}
		return ps;
	}

	setRate(rate: number) {
		const p = this.#player;
		if (!p || !this.#ready) return;
		const nearest = nearestRate(this.rates() ?? [1], rate);
		if (p.getPlaybackRate() !== nearest) p.setPlaybackRate(nearest);
	}

	setVolume(volume: number) {
		this.#volume = Math.min(1, Math.max(0, volume));
		this.#applyVolume();
		this.#events.emit('volume');
	}

	setMuted(muted: boolean) {
		this.#muted = muted;
		this.#applyVolume();
		this.#events.emit('volume');
	}

	get volume() {
		return this.#volume;
	}

	get muted() {
		return this.#player && this.#ready ? this.#player.isMuted() : this.#muted;
	}

	snapshot(): PlayerSnapshot {
		const p = this.#player;
		if (!p || !this.#ready) {
			return {
				ready: false,
				currentTime: 0,
				paused: true,
				buffering: false,
				seeking: false,
				ended: false,
				duration: null,
				rate: 1
			};
		}
		const s = p.getPlayerState();
		const d = this.live() ? 0 : p.getDuration();
		const seeking = this.#seekInFlight();
		return {
			ready: true,
			currentTime: seeking ? seeking.to : p.getCurrentTime() || 0,
			paused: !(s === S.PLAYING || (s === S.BUFFERING && this.#wantPlaying)),
			buffering: s === S.BUFFERING && this.#wantPlaying,
			seeking: !!seeking,
			ended: s === S.ENDED,
			duration: d > 0 && Number.isFinite(d) ? d : null,
			rate: p.getPlaybackRate() || 1
		};
	}

	/** What the player shows as loaded, from the start (the API offers no ranges). */
	buffered(): [number, number][] {
		const p = this.#player;
		if (!p || !this.#ready) return [];
		const d = p.getDuration();
		const f = p.getVideoLoadedFraction?.() ?? 0;
		return d > 0 && f > 0 ? [[0, Math.min(1, f) * d]] : [];
	}

	live(): boolean {
		const p = this.#player;
		if (!p || !this.#ready) return false;
		if (p.getVideoData?.()?.isLive) return true;
		// Duration 0 once the video has started means a stream without an end.
		const d = p.getDuration();
		return !Number.isFinite(d) || (d === 0 && this.#lastState === S.PLAYING);
	}

	/**
	 * The video's title as the player knows it: null until the video data of THIS video loaded.
	 * After `cueVideoById` the embed keeps reporting the previous video's data for a while.
	 */
	title(): string | null {
		const p = this.#player;
		if (!p || !this.#ready || !this.#videoId) return null;
		const d = p.getVideoData?.();
		if (!d || d.video_id !== this.#videoId) return null;
		const t = d.title;
		return typeof t === 'string' && t.trim() ? t.trim() : null;
	}

	rates(): number[] | null {
		const p = this.#player;
		if (!p || !this.#ready) return null;
		const r = p.getAvailablePlaybackRates?.();
		return r && r.length ? [...r].sort((a, b) => a - b) : null;
	}

	captions(): { on: boolean } | null {
		return this.#captionTracks.length ? { on: this.#captionsOn } : null;
	}

	setCaptions(on: boolean) {
		this.#captionsOn = on;
		this.#applyCaptions();
		this.#events.emit('change');
	}

	on: PlayerAdapter['on'] = (event, fn) => this.#events.on(event, fn);

	destroy() {
		this.#destroyed = true;
		if (this.#poll) clearInterval(this.#poll);
		this.#events.clear();
		try {
			this.#player?.destroy();
		} catch {
			/* iframe already gone */
		}
		this.#player = null;
		this.#host.replaceChildren();
	}

	/** Keeps the iframe out of the tab order (the shield already keeps the pointer out). */
	#lockIframe() {
		let f: HTMLIFrameElement | null = null;
		try {
			f = this.#player?.getIframe?.() ?? null;
		} catch {
			/* not created yet */
		}
		f ??= this.#host.querySelector('iframe');
		if (!f) return;
		f.tabIndex = -1;
		f.setAttribute('aria-hidden', 'true');
		f.title = 'YouTube video';
	}

	#applyVolume() {
		const p = this.#player;
		if (!p || !this.#ready) return;
		p.setVolume(Math.round(this.#volume * 100));
		if (this.#muted) p.mute();
		else p.unMute();
	}

	/**
	 * Captions module (undocumented but stable IFrame API: `getOptions()`, the `captions` module's
	 * `tracklist` / `track` options). YouTube may switch captions on by itself (uploader default,
	 * viewer locale), and `getOption('captions', 'track')` does not reflect "off", so the adapter
	 * owns the state and re-applies the viewer's choice whenever the module (re)loads.
	 */
	#refreshCaptions() {
		const p = this.#player;
		if (!p || !this.#ready) return;
		let loaded = false;
		let tracks: YTCaptionTrack[] = [];
		try {
			loaded = !!p.getOptions?.().includes('captions');
			if (loaded) {
				const list = p.getOption?.('captions', 'tracklist');
				if (Array.isArray(list)) tracks = (list as YTCaptionTrack[]).filter((t) => t?.languageCode);
			}
		} catch {
			/* module not available */
		}
		const had = this.#captionTracks.length;
		this.#captionTracks = tracks;
		if (loaded) this.#applyCaptions();
		if (had !== tracks.length) this.#events.emit('change');
	}

	#applyCaptions() {
		const p = this.#player;
		if (!p || !this.#ready) return;
		try {
			if (!p.getOptions?.().includes('captions')) return;
			if (this.#captionsOn && this.#captionTracks.length) {
				const lang = (navigator.language || 'en').slice(0, 2);
				const pick =
					this.#captionTracks.find((t) => t.languageCode.startsWith(lang) && t.kind !== 'asr') ??
					this.#captionTracks.find((t) => t.kind !== 'asr') ??
					this.#captionTracks[0];
				p.setOption?.('captions', 'track', { languageCode: pick.languageCode });
			} else {
				p.setOption?.('captions', 'track', {});
			}
		} catch {
			/* captions module went away */
		}
	}

	#checkDuration() {
		if (this.live()) return;
		const d = this.#player?.getDuration() ?? 0;
		if (d > 0 && d !== this.#duration) {
			this.#duration = d;
			this.#events.emit('duration', d);
		}
	}

	#startPolling() {
		if (this.#poll) clearInterval(this.#poll);
		this.#poll = setInterval(() => {
			const p = this.#player;
			if (!p || !this.#ready) return;
			const s = p.getPlayerState();
			if (s !== this.#lastState) {
				this.#lastState = s;
				this.#events.emit('change');
			}
			if (this.#duration == null) this.#checkDuration();
		}, POLL_MS);
	}
}

/** The available rate closest to the room's rate. */
export function nearestRate(rates: number[], rate: number): number {
	if (!rates.length) return 1;
	return rates.reduce((a, b) => (Math.abs(b - rate) < Math.abs(a - rate) ? b : a));
}

export function mapYouTubeError(code: number): PlayerError {
	switch (code) {
		case 101:
		case 150:
			return {
				kind: 'embed_refused',
				message: 'The owner of this video doesn’t allow embedding.'
			};
		case 100:
			return { kind: 'not_found', message: 'This video is private or no longer exists.' };
		case 2:
			return { kind: 'not_found', message: 'Not a valid YouTube video.' };
		case 5:
			return { kind: 'unsupported', message: 'This video can’t be played in your browser.' };
		default:
			return { kind: 'unknown', message: 'YouTube couldn’t play this video.' };
	}
}

/** Extracts the 11-character video id from common YouTube URL shapes. */
export function parseYouTubeId(url: string): string | null {
	try {
		const u = new URL(url);
		const host = u.hostname.replace(/^(www\.|m\.|music\.)/, '');
		let id: string | null = null;
		if (host === 'youtu.be') id = u.pathname.slice(1).split('/')[0];
		else if (host === 'youtube.com' || host === 'youtube-nocookie.com') {
			id =
				u.searchParams.get('v') ??
				/^\/(?:embed|shorts|live|v)\/([^/?#]+)/.exec(u.pathname)?.[1] ??
				null;
		}
		return id && /^[\w-]{11}$/.test(id) ? id : null;
	} catch {
		return null;
	}
}
