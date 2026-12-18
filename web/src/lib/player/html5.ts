/**
 * HTML5 adapter for `file`, `direct` and `hls` sources (video and audio).
 *
 * Wraps one <video> element owned by Player.svelte (audio plays through it too; the UI shows a
 * cover instead of the picture). hls.js is imported dynamically only for `.m3u8` sources on
 * browsers without native HLS (Firefox, Chrome before 141; Safari and newer Chrome play HLS
 * natively).
 *
 * Raw media element events are NEVER treated as user intent (ARCHITECTURE §5.4): a backgrounded
 * tab or a locked phone pausing the element must not pause the room. Intent only comes from
 * Sameframe's controls, keyboard shortcuts and Media Session handlers.
 */
import type { Media } from '../api/types';
import { HARD_THRESHOLD_HTML5, type PlayerSnapshot, type SyncCapabilities } from '../room/sync';
import { Emitter, type PlayResult, type PlayerAdapter, type PlayerError } from './adapter';

type HlsInstance = { destroy(): void };

const HAVE_METADATA = 1;
const HAVE_FUTURE_DATA = 3;

export class Html5Adapter implements PlayerAdapter {
	readonly kind = 'html5' as const;
	readonly capabilities: SyncCapabilities = { fineRate: true, hardThreshold: HARD_THRESHOLD_HTML5 };

	#el: HTMLVideoElement;
	#events = new Emitter();
	#hls: HlsInstance | null = null;
	#media: Media | null = null;
	#destroyed = false;
	#offs: (() => void)[] = [];
	#loadToken = 0;

	constructor(el: HTMLVideoElement) {
		this.#el = el;
		el.preload = 'auto';
		el.playsInline = true;
		el.setAttribute('playsinline', '');
		el.setAttribute('webkit-playsinline', '');
		el.disableRemotePlayback = false;
		// Seeking/nudging must not change the pitch.
		el.preservesPitch = true;

		const listen = (type: string, fn: () => void) => {
			el.addEventListener(type, fn);
			this.#offs.push(() => el.removeEventListener(type, fn));
		};
		const change = () => this.#events.emit('change');
		for (const t of [
			'play',
			'pause',
			'seeking',
			'seeked',
			'waiting',
			'playing',
			'canplay',
			'stalled'
		])
			listen(t, change);
		listen('loadedmetadata', () => {
			this.#emitDuration();
			this.#events.emit('ready');
			change();
		});
		listen('durationchange', () => this.#emitDuration());
		listen('ended', () => {
			this.#events.emit('ended');
			change();
		});
		listen('volumechange', () => this.#events.emit('volume'));
		listen('error', () => {
			const err = el.error;
			if (!err || !el.currentSrc) return;
			this.#events.emit('error', mapError(err));
		});
	}

	get element() {
		return this.#el;
	}

	async load(media: Media): Promise<void> {
		const token = ++this.#loadToken;
		this.#media = media;
		this.#teardownSource();
		const el = this.#el;
		el.playbackRate = 1;

		if (media.source === 'hls' && !canPlayNativeHls(el)) {
			const { default: Hls } = await import('hls.js');
			if (token !== this.#loadToken || this.#destroyed) return;
			if (Hls.isSupported()) {
				const hls = new Hls({ enableWorker: true, lowLatencyMode: false, startPosition: -1 });
				hls.on(Hls.Events.ERROR, (_e, data) => {
					if (!data.fatal) return;
					if (data.type === Hls.ErrorTypes.MEDIA_ERROR) {
						hls.recoverMediaError();
						return;
					}
					this.#events.emit('error', {
						kind: data.type === Hls.ErrorTypes.NETWORK_ERROR ? 'network' : 'unsupported',
						message: data.details
					});
				});
				hls.loadSource(media.url);
				hls.attachMedia(el);
				this.#hls = hls;
				return;
			}
		}
		el.src = media.url;
		el.load();
	}

	async play(): Promise<PlayResult> {
		try {
			await this.#el.play();
			return 'ok';
		} catch (e) {
			if (e instanceof DOMException && e.name === 'NotAllowedError') return 'blocked';
			// AbortError: interrupted by a pause()/load() — not a failure of the policy.
			return 'failed';
		}
	}

	pause() {
		if (!this.#el.paused) this.#el.pause();
	}

	seek(seconds: number) {
		const el = this.#el;
		const d = el.duration;
		el.currentTime =
			Number.isFinite(d) && d > 0 ? Math.min(Math.max(0, seconds), d) : Math.max(0, seconds);
	}

	setRate(rate: number) {
		if (this.#el.playbackRate !== rate) this.#el.playbackRate = rate;
	}

	setVolume(volume: number) {
		this.#el.volume = Math.min(1, Math.max(0, volume));
	}

	setMuted(muted: boolean) {
		this.#el.muted = muted;
	}

	get volume() {
		return this.#el.volume;
	}

	get muted() {
		return this.#el.muted;
	}

	snapshot(): PlayerSnapshot {
		const el = this.#el;
		const d = el.duration;
		return {
			ready: el.readyState >= HAVE_METADATA && !!this.#media,
			currentTime: el.currentTime,
			paused: el.paused,
			buffering: !el.paused && !el.ended && el.readyState < HAVE_FUTURE_DATA,
			seeking: el.seeking,
			ended: el.ended,
			duration: Number.isFinite(d) && d > 0 ? d : null,
			rate: el.playbackRate
		};
	}

	buffered(): [number, number][] {
		const b = this.#el.buffered;
		const out: [number, number][] = [];
		for (let i = 0; i < b.length; i++) out.push([b.start(i), b.end(i)]);
		return out;
	}

	live(): boolean {
		const el = this.#el;
		return !!this.#media && el.readyState >= HAVE_METADATA && el.duration === Infinity;
	}

	rates(): null {
		return null;
	}

	on: PlayerAdapter['on'] = (event, fn) => this.#events.on(event, fn);

	/** Drops the current source but keeps the adapter usable (room went idle / switched to YouTube). */
	unload() {
		this.#loadToken++;
		this.#media = null;
		this.#teardownSource();
	}

	destroy() {
		this.#destroyed = true;
		this.#loadToken++;
		for (const off of this.#offs) off();
		this.#offs = [];
		this.#events.clear();
		this.#teardownSource();
	}

	#teardownSource() {
		this.#hls?.destroy();
		this.#hls = null;
		const el = this.#el;
		if (el.getAttribute('src') || el.srcObject) {
			el.pause();
			el.removeAttribute('src');
			el.load();
		}
	}

	#emitDuration() {
		const d = this.#el.duration;
		if (Number.isFinite(d) && d > 0) this.#events.emit('duration', d);
	}
}

function canPlayNativeHls(el: HTMLMediaElement): boolean {
	return el.canPlayType('application/vnd.apple.mpegurl') !== '';
}

function mapError(err: MediaError): PlayerError {
	switch (err.code) {
		case MediaError.MEDIA_ERR_NETWORK:
			return { kind: 'network', message: err.message || 'Network error while loading the media.' };
		case MediaError.MEDIA_ERR_DECODE:
		case MediaError.MEDIA_ERR_SRC_NOT_SUPPORTED:
			return { kind: 'unsupported', message: err.message || 'This media format is not supported.' };
		default:
			return { kind: 'unknown', message: err.message || 'The media could not be played.' };
	}
}
