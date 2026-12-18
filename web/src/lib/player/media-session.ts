/**
 * Media Session integration (lock screen, hardware media keys, notification controls).
 * Handlers route to room commands — the browser never pauses the element on its own when a
 * handler is registered, so a media key cannot desynchronise a viewer from the room.
 */
import type { Media } from '../api/types';

export type MediaSessionHandlers = {
	play: () => void;
	pause: () => void;
	seekTo: (seconds: number) => void;
	seekBy: (delta: number) => void;
	next: (() => void) | null;
};

const supported = () => typeof navigator !== 'undefined' && 'mediaSession' in navigator;

function absolute(url: string): string {
	try {
		return new URL(url, location.href).href;
	} catch {
		return url;
	}
}

export function setMediaMetadata(media: Media | null) {
	if (!supported()) return;
	if (!media) {
		navigator.mediaSession.metadata = null;
		navigator.mediaSession.playbackState = 'none';
		return;
	}
	navigator.mediaSession.metadata = new MediaMetadata({
		title: media.title,
		artist: `Added by ${media.addedBy.name}`,
		album: 'Sameframe',
		artwork: media.thumbnail ? [{ src: absolute(media.thumbnail), sizes: '512x512' }] : []
	});
}

export function setMediaPlaybackState(
	playing: boolean,
	position?: { duration: number | null; position: number; rate: number }
) {
	if (!supported()) return;
	navigator.mediaSession.playbackState = playing ? 'playing' : 'paused';
	if (position && position.duration && position.duration > 0) {
		try {
			navigator.mediaSession.setPositionState({
				duration: position.duration,
				position: Math.min(position.position, position.duration),
				playbackRate: position.rate
			});
		} catch {
			/* invalid state (e.g. position > duration while loading) */
		}
	}
}

export function bindMediaSession(h: MediaSessionHandlers): () => void {
	if (!supported()) return () => {};
	const ms = navigator.mediaSession;
	const set = (action: MediaSessionAction, fn: MediaSessionActionHandler | null) => {
		try {
			ms.setActionHandler(action, fn);
		} catch {
			/* action unsupported by this browser */
		}
	};
	set('play', () => h.play());
	set('pause', () => h.pause());
	set('stop', () => h.pause());
	set('seekto', (d) => d.seekTime != null && h.seekTo(d.seekTime));
	set('seekbackward', (d) => h.seekBy(-(d.seekOffset ?? 10)));
	set('seekforward', (d) => h.seekBy(d.seekOffset ?? 10));
	set('nexttrack', h.next ? () => h.next?.() : null);
	return () => {
		for (const a of [
			'play',
			'pause',
			'stop',
			'seekto',
			'seekbackward',
			'seekforward',
			'nexttrack'
		] as const)
			set(a, null);
		ms.metadata = null;
	};
}
