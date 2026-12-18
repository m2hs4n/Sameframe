/**
 * The viewer's subtitle choices — all local to this browser, never sent to the room
 * (ARCHITECTURE §16): the last choice per film, a preferred language for the next film, the
 * display options and a timing offset per film.
 */
import type { Media, Subtitle } from '../api/types';
import { primary } from './lang';

export type SubSize = 'S' | 'M' | 'L' | 'XL';
export type SubBackground = 'none' | 'dim' | 'solid';
export type SubStyle = { size: SubSize; background: SubBackground };

export const DEFAULT_STYLE: SubStyle = { size: 'M', background: 'none' };
export const OFFSET_LIMIT = 10;

const KEY = {
	file: (fileId: string) => `sameframe.subs.file.${fileId}`,
	offset: (film: string) => `sameframe.subs.offset.${film}`,
	lang: 'sameframe.subs.lang',
	style: 'sameframe.subs.style'
};

/** Minimal storage interface (localStorage in the browser, a Map in tests). */
export type Store = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;

function browserStore(): Store | null {
	try {
		return typeof localStorage === 'undefined' ? null : localStorage;
	} catch {
		return null;
	}
}

function get(store: Store | null, key: string): string | null {
	try {
		return store?.getItem(key) ?? null;
	} catch {
		return null;
	}
}

function set(store: Store | null, key: string, value: string | null) {
	try {
		if (value === null) store?.removeItem(key);
		else store?.setItem(key, value);
	} catch {
		/* storage full or unavailable: choices just aren't remembered */
	}
}

/** A short stable key for a film: the library file id, else a hash of the media URL. */
export function filmKey(media: Pick<Media, 'source' | 'ref' | 'url'>): string {
	if (media.source === 'file' && media.ref) return media.ref;
	let h = 0x811c9dc5;
	for (let i = 0; i < media.url.length; i++) {
		h ^= media.url.charCodeAt(i);
		h = Math.imul(h, 0x01000193);
	}
	return `u${(h >>> 0).toString(36)}`;
}

/** A per-film choice: a track id or "off". */
export type FileChoice = string;
/** The preferred language: a BCP 47 tag, "off" (chosen explicitly) or null (never chosen). */
export type Preferred = string | null;

export class SubtitlePrefs {
	#store: Store | null;

	constructor(store: Store | null = browserStore()) {
		this.#store = store;
	}

	fileChoice(fileId: string): FileChoice | null {
		return get(this.#store, KEY.file(fileId));
	}

	preferred(): Preferred {
		return get(this.#store, KEY.lang);
	}

	/** The viewer picked a track (or "off") for this film. */
	remember(fileId: string | null, track: Subtitle | null) {
		if (fileId) set(this.#store, KEY.file(fileId), track ? track.id : 'off');
		if (!track) set(this.#store, KEY.lang, 'off');
		else if (track.language) set(this.#store, KEY.lang, track.language);
	}

	style(): SubStyle {
		try {
			const v = JSON.parse(get(this.#store, KEY.style) ?? 'null') as Partial<SubStyle> | null;
			const size = (['S', 'M', 'L', 'XL'] as const).find((s) => s === v?.size);
			const bg = (['none', 'dim', 'solid'] as const).find((s) => s === v?.background);
			return { size: size ?? DEFAULT_STYLE.size, background: bg ?? DEFAULT_STYLE.background };
		} catch {
			return { ...DEFAULT_STYLE };
		}
	}

	setStyle(style: SubStyle) {
		set(this.#store, KEY.style, JSON.stringify(style));
	}

	offset(film: string): number {
		const n = Number(get(this.#store, KEY.offset(film)));
		return Number.isFinite(n) ? clampOffset(n) : 0;
	}

	setOffset(film: string, offset: number) {
		const v = clampOffset(offset);
		set(this.#store, KEY.offset(film), v === 0 ? null : String(v));
	}
}

/** −10 … +10 s in 0.1 s steps. */
export function clampOffset(v: number): number {
	const c = Math.max(-OFFSET_LIMIT, Math.min(OFFSET_LIMIT, v));
	return Math.round(c * 10) / 10 || 0;
}

/** The track matching a preferred language: the exact tag first, then the primary subtag. */
export function matchLanguage(tracks: Subtitle[], tag: string): Subtitle | null {
	const t = tag.toLowerCase();
	const exact = tracks.find((x) => x.language?.toLowerCase() === t);
	if (exact) return exact;
	const p = primary(tag);
	return tracks.find((x) => x.language && primary(x.language) === p) ?? null;
}

/**
 * The track to show when a film loads: this film's last choice if that track still exists
 * (or "off") → else the preferred language → else none.
 */
export function chooseTrack(
	tracks: Subtitle[],
	fileChoice: FileChoice | null,
	preferred: Preferred
): Subtitle | null {
	if (fileChoice === 'off') return null;
	if (fileChoice) {
		const t = tracks.find((x) => x.id === fileChoice);
		if (t) return t;
	}
	if (!preferred || preferred === 'off') return null;
	return matchLanguage(tracks, preferred);
}
