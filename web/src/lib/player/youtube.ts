/**
 * YouTube adapter (IFrame Player API). The native controls stay on (quality, captions);
 * user intent on them is detected by reconciliation (see reconcile.ts). The API script is
 * loaded lazily, once, the first time a room plays a YouTube video.
 */
import type { Media } from '../api/types';
import { HARD_THRESHOLD_YOUTUBE, type PlayerSnapshot, type SyncCapabilities } from '../room/sync';
import { localNow } from '../room/clock';
import { Emitter, type PlayResult, type PlayerAdapter, type PlayerError } from './adapter';
import { IntentReconciler, POLL_MS, type PollState } from './reconcile';

/* ---- Minimal typings for the parts of the IFrame API we use. ---------------------------- */

type YTPlayerState = -1 | 0 | 1 | 2 | 3 | 5;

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
	setVolume(v: number): void;
	getVolume(): number;
	mute(): void;
	unMute(): void;
	isMuted(): boolean;
	destroy(): void;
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
	#reconciler = new IntentReconciler();
	#poll: ReturnType<typeof setInterval> | null = null;
	#destroyed = false;
	/** What we last asked for (YouTube reports BUFFERING both while playing and seeking paused). */
	#wantPlaying = false;
	#media: Media | null = null;
	#lastState: YTPlayerState = S.UNSTARTED;
	#duration: number | null = null;
	#volume = 1;
	#muted = false;
	/** The player reported an error for the current video (101/150, …): don't try to play. */
	#failed = false;

	constructor(host: HTMLElement) {
		this.#host = host;
	}

	async load(media: Media): Promise<void> {
		this.#media = media;
		this.#duration = null;
		this.#reconciler.reset();
		this.#wantPlaying = false;
		this.#failed = false;
		const videoId = media.ref ?? parseYouTubeId(media.url);
		if (!videoId) {
			this.#failed = true;
			this.#events.emit('error', { kind: 'not_found', message: 'Not a valid YouTube link.' });
			return;
		}
		if (this.#player && this.#ready) {
			this.#markSelf();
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
		this.#markSelf();
		this.#player = new YT.Player(mount, {
			videoId,
			width: '100%',
			height: '100%',
			playerVars: {
				playsinline: 1,
				controls: 1,
				rel: 0,
				autoplay: 0,
				enablejsapi: 1,
				origin: location.origin
			},
			events: {
				onReady: () => {
					if (this.#destroyed) return;
					this.#ready = true;
					this.#applyVolume();
					this.#startPolling();
					this.#events.emit('ready');
					this.#events.emit('change');
				},
				onStateChange: (e) => {
					this.#lastState = e.data;
					if (e.data === S.ENDED) this.#events.emit('ended');
					if (e.data === S.PLAYING) this.#checkDuration();
					this.#events.emit('change');
				},
				onError: (e) => {
					this.#failed = true;
					this.#events.emit('error', mapYouTubeError(e.data));
				},
				onPlaybackRateChange: () => this.#events.emit('change')
			}
		});
	}

	play(): Promise<PlayResult> {
		const p = this.#player;
		if (!p || !this.#ready || this.#failed) return Promise.resolve('failed');
		this.#wantPlaying = true;
		this.#reconciler.want('playing');
		this.#markSelf();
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
		this.#reconciler.want('paused');
		const p = this.#player;
		if (!p || !this.#ready) return;
		const s = p.getPlayerState();
		if (s === S.PAUSED || s === S.CUED || s === S.UNSTARTED || s === S.ENDED) return;
		this.#markSelf();
		p.pauseVideo();
	}

	seek(seconds: number) {
		if (!this.#player || !this.#ready) return;
		this.#markSelf();
		this.#player.seekTo(Math.max(0, seconds), true);
	}

	setRate(rate: number) {
		const p = this.#player;
		if (!p || !this.#ready) return;
		const rates = p.getAvailablePlaybackRates?.() ?? [1];
		const nearest = rates.reduce((a, b) => (Math.abs(b - rate) < Math.abs(a - rate) ? b : a), 1);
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
		const d = p.getDuration();
		return {
			ready: true,
			currentTime: p.getCurrentTime() || 0,
			paused: !(s === S.PLAYING || (s === S.BUFFERING && this.#wantPlaying)),
			buffering: s === S.BUFFERING && this.#wantPlaying,
			seeking: false,
			ended: s === S.ENDED,
			duration: d > 0 ? d : null,
			rate: p.getPlaybackRate() || 1
		};
	}

	buffered(): [number, number][] {
		return [];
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

	#markSelf() {
		this.#reconciler.markSelf(localNow());
	}

	#applyVolume() {
		const p = this.#player;
		if (!p || !this.#ready) return;
		p.setVolume(Math.round(this.#volume * 100));
		if (this.#muted) p.mute();
		else p.unMute();
	}

	#checkDuration() {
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
			if (!p || !this.#ready || !this.#media) return;
			const s = p.getPlayerState();
			const state: PollState =
				s === S.PLAYING
					? 'playing'
					: s === S.PAUSED
						? 'paused'
						: s === S.BUFFERING
							? 'buffering'
							: s === S.ENDED
								? 'ended'
								: 'other';
			const intents = this.#reconciler.poll({
				now: localNow(),
				state,
				time: p.getCurrentTime() || 0,
				rate: p.getPlaybackRate() || 1,
				visible: document.visibilityState === 'visible'
			});
			if (s !== this.#lastState) {
				this.#lastState = s;
				this.#events.emit('change');
			}
			for (const intent of intents) {
				// A user who presses play/pause on the native UI changes what we want.
				if (intent.type === 'play') this.#wantPlaying = true;
				if (intent.type === 'pause') this.#wantPlaying = false;
				this.#events.emit('intent', intent);
			}
			if (this.#duration == null) this.#checkDuration();
		}, POLL_MS);
	}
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
