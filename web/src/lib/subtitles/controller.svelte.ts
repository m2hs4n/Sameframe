/**
 * One viewer's subtitles in the room player (DESIGN §9.2, ARCHITECTURE §16): which track is on,
 * its cues, a file opened from this device, display options and the timing offset. Entirely
 * local: nothing here is ever sent to the room.
 */
import type { Media, Subtitle } from '../api/types';
import { CueIndex, parseSrt, parseVtt, textFormatOf } from './cues';
import { decodeSubtitle, detectEncoding, suggestsArabicScript } from './decode';
import { chooseTrack, clampOffset, filmKey, SubtitlePrefs, type SubStyle } from './prefs';

/** A subtitle file opened from this device for this viewer only (not uploaded). */
export type LocalSubtitle = {
	name: string;
	bytes: Uint8Array;
	/** The encoding in use (detected or chosen). */
	encoding: string;
};

export type ActiveSubtitle =
	{ kind: 'track'; track: Subtitle } | { kind: 'local'; file: LocalSubtitle } | null;

/** Largest local file accepted (the server's upload limit). */
export const LOCAL_MAX_BYTES = 5 * 1024 * 1024;

/** Parsed tracks, per URL (the URL changes when the content does). */
// Plain cache outside any component; nothing renders from it.
// eslint-disable-next-line svelte/prefer-svelte-reactivity
const trackCache = new Map<string, Promise<CueIndex>>();

async function fetchTrack(url: string): Promise<CueIndex> {
	let p = trackCache.get(url);
	if (!p) {
		p = (async () => {
			const res = await fetch(url, { credentials: 'same-origin' });
			if (!res.ok) throw new Error(`subtitles ${res.status}`);
			return new CueIndex(parseVtt(await res.text()));
		})();
		trackCache.set(url, p);
		p.catch(() => trackCache.delete(url));
	}
	return p;
}

/** The browser's languages (for the local-file encoding guess). */
function viewerLanguages(): readonly string[] {
	if (typeof navigator === 'undefined') return [];
	return navigator.languages?.length ? navigator.languages : [navigator.language];
}

export class SubtitleController {
	/** The current film's tracks (live: follows `Media.subtitles` broadcasts). */
	tracks = $state.raw<Subtitle[]>([]);
	active = $state.raw<ActiveSubtitle>(null);
	/** Cues of the active subtitle; null while loading or off. */
	index = $state.raw<CueIndex | null>(null);
	loading = $state(false);
	/** Why the active subtitle can't be shown, or null. */
	error = $state<string | null>(null);
	style = $state<SubStyle>({ size: 'M', background: 'none' });
	/** Seconds; positive = subtitles later. Per film and per viewer. */
	offset = $state(0);

	#prefs: SubtitlePrefs;
	#media: Media | null = null;
	#token = 0;
	/** What `c` turns back on. */
	#last: { kind: 'track'; id: string } | { kind: 'local'; file: LocalSubtitle } | null = null;

	constructor(prefs = new SubtitlePrefs()) {
		this.#prefs = prefs;
		this.style = prefs.style();
	}

	/** The library file id of the current film, or null for direct links / streams. */
	get fileId(): string | null {
		const m = this.#media;
		return m?.source === 'file' ? m.ref : null;
	}

	get on(): boolean {
		return this.active !== null;
	}

	/** A new film (or none): pick the remembered track, drop any local file. */
	setMedia(media: Media | null) {
		const changed = media?.id !== this.#media?.id;
		this.#media = media;
		if (!changed) {
			this.updateTracks(media?.subtitles ?? []);
			return;
		}
		this.#last = null;
		this.tracks = media?.source === 'file' ? (media.subtitles ?? []) : [];
		this.offset = media ? this.#prefs.offset(filmKey(media)) : 0;
		const fileId = this.fileId;
		const pick = chooseTrack(
			this.tracks,
			fileId ? this.#prefs.fileChoice(fileId) : null,
			this.#prefs.preferred()
		);
		this.#show(pick ? { kind: 'track', track: pick } : null);
	}

	/** The server sent a new list for the current film (a track was added, renamed, deleted). */
	updateTracks(tracks: Subtitle[]) {
		if (this.#media?.source !== 'file') return;
		this.tracks = tracks;
		const a = this.active;
		if (a?.kind !== 'track') return;
		const now = tracks.find((t) => t.id === a.track.id);
		// A removed active track falls back to off (not remembered: the viewer didn't choose it).
		if (!now) this.#show(null);
		else if (now.url !== a.track.url) this.#show({ kind: 'track', track: now });
		else if (now !== a.track) this.active = { kind: 'track', track: now };
	}

	/** A track this viewer just added (listed before the server's broadcast arrives). */
	adopt(track: Subtitle) {
		if (this.fileId !== track.fileId || this.tracks.some((t) => t.id === track.id)) return;
		this.tracks = [...this.tracks, track];
	}

	/** The viewer picked a track, or "Off" (null). Remembered for this film and the next ones. */
	select(track: Subtitle | null) {
		this.#prefs.remember(this.fileId, track);
		this.#show(track ? { kind: 'track', track } : null);
	}

	/** `c`: off ↔ the last used track. Returns false when there is nothing to turn on. */
	toggle(): boolean {
		if (this.active) {
			this.select(null);
			return true;
		}
		const last = this.#last;
		if (last?.kind === 'local') {
			this.#show({ kind: 'local', file: last.file }, this.#parseLocal(last.file));
			return true;
		}
		const track =
			(last && this.tracks.find((t) => t.id === last.id)) ||
			chooseTrack(this.tracks, null, this.#prefs.preferred()) ||
			this.tracks[0];
		if (!track) return false;
		this.select(track);
		return true;
	}

	/** Opens a `.srt` / `.vtt` from this device (this viewer only, not uploaded). */
	async openLocal(file: File): Promise<void> {
		if (!textFormatOf(file.name)) {
			throw new Error('Choose an .srt or .vtt file. Other formats can be added to the film.');
		}
		if (file.size > LOCAL_MAX_BYTES) throw new Error('This file is too large (more than 5 MB).');
		const bytes = new Uint8Array(await file.arrayBuffer());
		const encoding = detectEncoding(bytes, this.#arabicHint());
		const local: LocalSubtitle = { name: file.name, bytes, encoding };
		const index = this.#parseLocal(local);
		if (!index.size) throw new Error('No subtitles found in this file.');
		this.#show({ kind: 'local', file: local }, index);
	}

	/** Re-decodes the local file with another encoding. */
	setLocalEncoding(encoding: string) {
		const a = this.active;
		if (a?.kind !== 'local') return;
		const file = { ...a.file, encoding };
		this.#show({ kind: 'local', file }, this.#parseLocal(file));
	}

	setStyle(patch: Partial<SubStyle>) {
		this.style = { ...this.style, ...patch };
		this.#prefs.setStyle(this.style);
	}

	setOffset(offset: number) {
		this.offset = clampOffset(offset);
		if (this.#media) this.#prefs.setOffset(filmKey(this.#media), this.offset);
	}

	#arabicHint(): boolean {
		return suggestsArabicScript([...viewerLanguages(), ...this.tracks.map((t) => t.language)]);
	}

	#parseLocal(file: LocalSubtitle): CueIndex {
		const { text } = decodeSubtitle(file.bytes, {
			arabicScript: false,
			forced: file.encoding
		});
		return new CueIndex(textFormatOf(file.name) === 'srt' ? parseSrt(text) : parseVtt(text));
	}

	#show(next: ActiveSubtitle, ready?: CueIndex) {
		const token = ++this.#token;
		this.active = next;
		this.error = null;
		if (next?.kind === 'track') this.#last = { kind: 'track', id: next.track.id };
		else if (next?.kind === 'local') this.#last = { kind: 'local', file: next.file };
		if (!next) {
			this.index = null;
			this.loading = false;
			return;
		}
		if (ready) {
			this.index = ready;
			this.loading = false;
			return;
		}
		if (next.kind !== 'track') return;
		this.index = null;
		this.loading = true;
		fetchTrack(next.track.url).then(
			(index) => {
				if (token !== this.#token) return;
				this.index = index;
				this.loading = false;
			},
			() => {
				if (token !== this.#token) return;
				this.loading = false;
				this.error = 'These subtitles couldn’t be loaded.';
			}
		);
	}
}
