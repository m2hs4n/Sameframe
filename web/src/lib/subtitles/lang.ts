/**
 * Language names for subtitle tracks: every language is shown by its own name ("فارسی",
 * "Deutsch"), via `Intl.DisplayNames` in that language, with the English name for searching.
 */
import type { Subtitle, SubtitleOrigin } from '../api/types';

/** A loose BCP 47 check, enough to accept free entry ("fa", "pt-BR", "zh-Hant", "sr-Latn-RS"). */
export const LANGUAGE_TAG_RE = /^[a-zA-Z]{2,3}(?:-[a-zA-Z0-9]{2,8})*$/;

const cache = new Map<string, string | null>();

function capitalise(s: string, locale: string): string {
	try {
		return s.charAt(0).toLocaleUpperCase(locale) + s.slice(1);
	} catch {
		return s.charAt(0).toUpperCase() + s.slice(1);
	}
}

function displayName(tag: string, inLocale: string): string | null {
	const key = `${inLocale}|${tag}`;
	if (cache.has(key)) return cache.get(key)!;
	let name: string | null = null;
	try {
		const n = new Intl.DisplayNames([inLocale], { type: 'language', fallback: 'none' }).of(tag);
		if (n && n.toLowerCase() !== tag.toLowerCase()) name = capitalise(n, inLocale);
	} catch {
		name = null;
	}
	cache.set(key, name);
	return name;
}

/** The language's name in its own language ("فارسی" for fa), or null when unknown. */
export function nativeName(tag: string | null | undefined): string | null {
	if (!tag || !LANGUAGE_TAG_RE.test(tag)) return null;
	return displayName(tag, tag);
}

/** The language's English name ("Persian" for fa), or null when unknown. */
export function englishName(tag: string | null | undefined): string | null {
	if (!tag || !LANGUAGE_TAG_RE.test(tag)) return null;
	return displayName(tag, 'en');
}

/** Primary subtag, lower case ("pt" for "pt-BR"). */
export function primary(tag: string): string {
	return tag.toLowerCase().split(/[-_]/)[0];
}

const ORIGIN_HINT: Record<SubtitleOrigin, string> = {
	embedded: 'From the file',
	upload: 'Added',
	download: 'Downloaded'
};

export function originLabel(origin: SubtitleOrigin): string {
	return ORIGIN_HINT[origin];
}

export type TrackTitle = {
	id: string;
	/** The language in its own language, else the label. */
	title: string;
	/** The label when it says more than the language ("SDH", "Forced"), else null. */
	detail: string | null;
	/** Origin, only when two entries would otherwise look the same. */
	hint: string | null;
	lang: string | null;
};

const fold = (s: string) => s.trim().toLocaleLowerCase();

/** How each track is named in the CC menu and the library (DESIGN §9.2). */
export function trackTitles(tracks: Subtitle[]): TrackTitle[] {
	const out = tracks.map((t): TrackTitle => {
		const own = nativeName(t.language);
		const en = englishName(t.language);
		const title = own ?? t.label;
		const known = [own, en, t.language].filter((x): x is string => !!x).map(fold);
		const detail = own && !known.includes(fold(t.label)) ? t.label : null;
		return { id: t.id, title, detail, hint: null, lang: t.language };
	});
	const key = (x: TrackTitle) => `${fold(x.title)}|${fold(x.detail ?? '')}`;
	const counts = new Map<string, number>();
	for (const x of out) counts.set(key(x), (counts.get(key(x)) ?? 0) + 1);
	out.forEach((x, i) => {
		if ((counts.get(key(x)) ?? 0) > 1) x.hint = originLabel(tracks[i].origin);
	});
	// Origins can collide too (two uploads of "English"): number what is still the same.
	const seen = new Map<string, number>();
	for (const x of out) {
		if (!x.hint) continue;
		const k = `${key(x)}|${x.hint}`;
		const n = (seen.get(k) ?? 0) + 1;
		seen.set(k, n);
		if (n > 1) x.hint = `${x.hint} ${n}`;
	}
	return out;
}

/** Common subtitle languages for the language picker (searchable; free entry allowed). */
export const COMMON_LANGUAGES = [
	'fa',
	'en',
	'ar',
	'tr',
	'de',
	'fr',
	'es',
	'it',
	'pt',
	'pt-BR',
	'ru',
	'uk',
	'zh-Hans',
	'zh-Hant',
	'ja',
	'ko',
	'hi',
	'ur',
	'ps',
	'ku',
	'ckb',
	'az',
	'hy',
	'ka',
	'he',
	'el',
	'nl',
	'sv',
	'no',
	'da',
	'fi',
	'pl',
	'cs',
	'hu',
	'ro',
	'bg',
	'sr',
	'hr',
	'id',
	'ms',
	'th',
	'vi',
	'tl'
];

export type LanguageOption = { tag: string; own: string; english: string };

export function languageOption(tag: string): LanguageOption {
	return { tag, own: nativeName(tag) ?? tag, english: englishName(tag) ?? tag };
}

/** Languages matching a search ("pers", "فار", "pt-b"); the typed tag first when it is valid. */
export function searchLanguages(q: string, limit = 8): LanguageOption[] {
	const s = fold(q);
	const all = COMMON_LANGUAGES.map(languageOption);
	if (!s) return all.slice(0, limit);
	const hits = all.filter(
		(o) => fold(o.tag).startsWith(s) || fold(o.own).includes(s) || fold(o.english).includes(s)
	);
	const typed = q.trim();
	if (
		LANGUAGE_TAG_RE.test(typed) &&
		!hits.some((o) => fold(o.tag) === fold(typed)) &&
		englishName(typed)
	)
		hits.unshift(languageOption(typed));
	return hits.slice(0, limit);
}
