import { describe, expect, it } from 'vitest';
import type { Subtitle } from '../api/types';
import {
	CueIndex,
	cueText,
	cueTime,
	decodeEntities,
	parseCueText,
	parseSrt,
	parseTimestamp,
	parseVtt,
	textFormatOf,
	type Cue
} from './cues';
import { decodeSubtitle, detectEncoding, encodingValue, suggestsArabicScript } from './decode';
import { englishName, nativeName, searchLanguages, trackTitles } from './lang';
import {
	chooseTrack,
	clampOffset,
	filmKey,
	matchLanguage,
	SubtitlePrefs,
	type Store
} from './prefs';

const cue = (start: number, end: number, text = `${start}`): Cue => ({
	start,
	end,
	lines: [[{ text }]]
});

describe('WebVTT parser', () => {
	it('parses timestamps with and without hours, dot or comma', () => {
		expect(parseTimestamp('00:01.500')).toBe(1.5);
		expect(parseTimestamp('01:02:03.004')).toBeCloseTo(3723.004);
		expect(parseTimestamp('00:00:02,5')).toBe(2.5);
		expect(parseTimestamp('1:60.000')).toBeNull();
		expect(parseTimestamp('nope')).toBeNull();
	});

	it('reads multi-line cues, identifiers, CRLF, a BOM and skips header / NOTE / STYLE', () => {
		const vtt =
			'\uFEFFWEBVTT - a title\r\n\r\nNOTE a comment\r\nspanning lines\r\n\r\nSTYLE\r\n::cue { color: red }\r\n\r\n' +
			'intro\r\n00:01.000 --> 00:03.000 align:start line:0\r\nFirst line\r\nSecond line\r\n\r\n' +
			'00:00:04.000 --> 00:00:05.000\r\nNo id, hours\r\n';
		const cues = parseVtt(vtt);
		expect(cues).toHaveLength(2);
		expect(cues[0]).toMatchObject({ start: 1, end: 3 });
		expect(cueText(cues[0])).toBe('First line\nSecond line');
		expect(cues[0].lines).toHaveLength(2);
		expect(cues[1]).toMatchObject({ start: 4, end: 5 });
	});

	it('skips malformed blocks and keeps the rest', () => {
		const cues = parseVtt(
			'WEBVTT\n\n00:01.000 --> garbage\nbad\n\njust text\n\n00:05.000 --> 00:04.000\nbackwards\n\n00:06.000 --> 00:07.000\nok\n\n00:08.000 --> 00:09.000\n\n'
		);
		expect(cues.map(cueText)).toEqual(['ok']);
	});

	it('keeps <i> <b> <u> as styles across lines and strips other tags and voices', () => {
		const lines = parseCueText(
			'<v Roger Bingham><i>Hello <b>there</b></i>\n<i>still italic <c.yellow>x</c></i> <font color="red">red</font> <u>u</u>'
		);
		expect(lines).toEqual([
			[
				{ text: 'Hello ', i: true },
				{ text: 'there', i: true, b: true }
			],
			[{ text: 'still italic x', i: true }, { text: ' red ' }, { text: 'u', u: true }]
		]);
		expect(parseCueText('<script>alert(1)</script>')).toEqual([[{ text: 'alert(1)' }]]);
	});

	it('decodes entities and strips ASS override blocks', () => {
		expect(decodeEntities('a &amp; b &lt;i&gt; &#1601; &#x6cc; &nbsp;&lrm;&bogus;')).toBe(
			'a & b <i> ف ی  ‎&bogus;'
		);
		expect(cueText(cue(0, 1)).length).toBeGreaterThan(0);
		expect(parseCueText('{\\an8}Top &amp; more')).toEqual([[{ text: 'Top & more' }]]);
	});
});

describe('SRT', () => {
	it('converts SubRip to cues', () => {
		const srt =
			'1\r\n00:00:01,000 --> 00:00:02,500\r\nسلام دنیا\r\nخط دوم\r\n\r\n2\r\n00:00:03,000 --> 00:00:04,000\r\n<i>Bye</i>\r\n\r\n';
		const cues = parseSrt(srt);
		expect(cues).toHaveLength(2);
		expect(cues[0]).toMatchObject({ start: 1, end: 2.5 });
		expect(cueText(cues[0])).toBe('سلام دنیا\nخط دوم');
		expect(cues[1].lines[0]).toEqual([{ text: 'Bye', i: true }]);
		expect(textFormatOf('Film.fa.SRT')).toBe('srt');
		expect(textFormatOf('a.vtt')).toBe('vtt');
		expect(textFormatOf('a.ass')).toBeNull();
	});
});

describe('active cue lookup', () => {
	it('finds overlapping cues in start order, with half-open ends', () => {
		const idx = new CueIndex([cue(5, 6), cue(0, 10, 'long'), cue(2, 3), cue(2.5, 4)]);
		expect(idx.at(-1)).toEqual([]);
		expect(idx.at(0).map(cueText)).toEqual(['long']);
		expect(idx.at(2.7).map(cueText)).toEqual(['long', '2', '2.5']);
		expect(idx.at(3).map(cueText)).toEqual(['long', '2.5']);
		expect(idx.at(5.5).map(cueText)).toEqual(['long', '5']);
		expect(idx.at(10)).toEqual([]);
		expect(new CueIndex([]).at(1)).toEqual([]);
	});

	it('applies the offset: a positive offset shows cues later', () => {
		const idx = new CueIndex([cue(10, 12)]);
		expect(idx.at(cueTime(10.5, 0))).toHaveLength(1);
		expect(idx.at(cueTime(10.5, 2))).toHaveLength(0);
		expect(idx.at(cueTime(12.5, 2))).toHaveLength(1);
		expect(idx.at(cueTime(9, -1.5))).toHaveLength(1);
	});

	it('stays fast on large files', () => {
		const cues = Array.from({ length: 5000 }, (_, i) => cue(i * 2, i * 2 + 1.5));
		const idx = new CueIndex(cues);
		expect(idx.at(4001).map((c) => c.start)).toEqual([4000]);
		expect(idx.at(4001.7)).toEqual([]);
	});
});

describe('local decoding', () => {
	// "سلام" in Windows-1256.
	const persian1256 = new Uint8Array([0xd3, 0xe1, 0xc7, 0xe3]);

	it('honours a BOM and strict UTF-8', () => {
		const utf8 = new TextEncoder().encode('سلام');
		expect(detectEncoding(utf8, false)).toBe('UTF-8');
		expect(
			decodeSubtitle(new Uint8Array([0xef, 0xbb, 0xbf, ...utf8]), { arabicScript: false })
		).toEqual({
			text: 'سلام',
			encoding: 'UTF-8'
		});
		const le = new Uint8Array([0xff, 0xfe, 0x41, 0x00]);
		expect(decodeSubtitle(le, { arabicScript: false })).toEqual({
			text: 'A',
			encoding: 'UTF-16LE'
		});
	});

	it('falls back to Windows-1256 with an Arabic-script hint, else Windows-1252', () => {
		expect(decodeSubtitle(persian1256, { arabicScript: true })).toEqual({
			text: 'سلام',
			encoding: 'windows-1256'
		});
		expect(decodeSubtitle(persian1256, { arabicScript: false }).encoding).toBe('windows-1252');
		expect(decodeSubtitle(persian1256, { arabicScript: false, forced: 'windows-1256' }).text).toBe(
			'سلام'
		);
		expect(decodeSubtitle(persian1256, { arabicScript: true, forced: 'no-such' }).encoding).toBe(
			'windows-1256'
		);
	});

	it('reads the hint from language tags', () => {
		expect(suggestsArabicScript(['en-US', 'fa-IR'])).toBe(true);
		expect(suggestsArabicScript(['ar'])).toBe(true);
		expect(suggestsArabicScript(['pa-Arab'])).toBe(true);
		expect(suggestsArabicScript(['en', null, 'de'])).toBe(false);
		expect(encodingValue('utf-8')).toBe('UTF-8');
		expect(encodingValue('gbk')).toBe('GBK');
	});
});

const track = (
	id: string,
	language: string | null,
	label: string,
	origin: Subtitle['origin'] = 'upload'
): Subtitle => ({
	id,
	fileId: 'f1',
	label,
	language,
	origin,
	url: `/api/subtitles/${id}.vtt?v=1`,
	createdAt: 0
});

describe('language names', () => {
	it('names a language in its own language', () => {
		expect(nativeName('fa')).toBe('فارسی');
		expect(nativeName('de')).toBe('Deutsch');
		expect(englishName('fa')).toBe('Persian');
		expect(nativeName(null)).toBeNull();
		expect(nativeName('not a tag')).toBeNull();
	});

	it('adds the label when it says more and the origin when entries collide', () => {
		const t = trackTitles([
			track('a', 'en', 'English', 'embedded'),
			track('b', 'en', 'English', 'upload'),
			track('c', 'en', 'English SDH'),
			track('d', 'fa', 'Persian'),
			track('e', null, 'Commentary')
		]);
		expect(t.map((x) => [x.title, x.detail, x.hint])).toEqual([
			['English', null, 'From the file'],
			['English', null, 'Added'],
			['English', 'English SDH', null],
			['فارسی', null, null],
			['Commentary', null, null]
		]);
	});

	it('searches common languages by tag, own name and English name; free tags allowed', () => {
		expect(searchLanguages('pers')[0].tag).toBe('fa');
		expect(searchLanguages('فار')[0].tag).toBe('fa');
		expect(searchLanguages('pt').map((o) => o.tag)).toContain('pt-BR');
		expect(searchLanguages('gsw')[0].tag).toBe('gsw');
	});
});

class MapStore implements Store {
	map = new Map<string, string>();
	getItem(k: string) {
		return this.map.get(k) ?? null;
	}
	setItem(k: string, v: string) {
		this.map.set(k, v);
	}
	removeItem(k: string) {
		this.map.delete(k);
	}
}

describe('subtitle choice', () => {
	const tracks = [track('en1', 'en', 'English'), track('fa1', 'fa-IR', 'Persian')];

	it('per-film choice → preferred language → off', () => {
		expect(chooseTrack(tracks, 'fa1', 'en')?.id).toBe('fa1');
		expect(chooseTrack(tracks, 'off', 'en')).toBeNull();
		// The remembered track was deleted: the preferred language decides.
		expect(chooseTrack(tracks, 'gone', 'en')?.id).toBe('en1');
		expect(chooseTrack(tracks, null, 'off')).toBeNull();
		expect(chooseTrack(tracks, null, null)).toBeNull();
		// Exact tag first, then the primary subtag.
		expect(chooseTrack(tracks, null, 'fa')?.id).toBe('fa1');
		expect(matchLanguage([track('x', 'pt', 'P'), track('y', 'pt-BR', 'B')], 'pt-BR')?.id).toBe('y');
		expect(chooseTrack(tracks, null, 'de')).toBeNull();
	});

	it('remembers choices, the preferred language and options locally', () => {
		const store = new MapStore();
		const prefs = new SubtitlePrefs(store);
		prefs.remember('f1', tracks[1]);
		expect(prefs.fileChoice('f1')).toBe('fa1');
		expect(prefs.preferred()).toBe('fa-IR');
		// Off, chosen explicitly, stops auto-selection until a track is picked again.
		prefs.remember('f1', null);
		expect(prefs.fileChoice('f1')).toBe('off');
		expect(prefs.preferred()).toBe('off');
		prefs.remember('f2', tracks[0]);
		expect(prefs.preferred()).toBe('en');

		expect(prefs.style()).toEqual({ size: 'M', background: 'none' });
		prefs.setStyle({ size: 'XL', background: 'dim' });
		expect(new SubtitlePrefs(store).style()).toEqual({ size: 'XL', background: 'dim' });
		store.setItem('sameframe.subs.style', '{bad json');
		expect(prefs.style()).toEqual({ size: 'M', background: 'none' });

		prefs.setOffset('f1', 2.04);
		expect(prefs.offset('f1')).toBe(2);
		expect(prefs.offset('f2')).toBe(0);
		prefs.setOffset('f1', 0);
		expect(store.map.has('sameframe.subs.offset.f1')).toBe(false);
	});

	it('clamps offsets and keys films', () => {
		expect(clampOffset(12)).toBe(10);
		expect(clampOffset(-0.04)).toBe(0);
		expect(clampOffset(0.15)).toBe(0.2);
		expect(filmKey({ source: 'file', ref: 'f1', url: '/api/files/f1/stream' })).toBe('f1');
		const a = filmKey({ source: 'direct', ref: null, url: 'https://x/a.mp4' });
		expect(a).toMatch(/^u[0-9a-z]+$/);
		expect(a).not.toBe(filmKey({ source: 'direct', ref: null, url: 'https://x/b.mp4' }));
	});
});
