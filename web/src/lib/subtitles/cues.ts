/**
 * Subtitle cues for Sameframe's own renderer (DESIGN §9.2): a small WebVTT parser, SRT → cues for
 * files opened from the viewer's device, and the active-cue lookup.
 *
 * Framework-free and DOM-free: cue text becomes lines of styled runs; the overlay builds DOM
 * nodes from them with `createElement` / `textContent` — cue text is never parsed as HTML.
 * Only `<i>`, `<b>` and `<u>` survive; every other tag (voice spans, classes, ruby, font,
 * timestamps) is dropped and its text kept. Cue settings are ignored: Sameframe places cues itself.
 */

/** A run of text with the styles of the tags around it. */
export type Run = { text: string; i?: boolean; b?: boolean; u?: boolean };
/** One displayed line (lines are split at line breaks in the cue text). */
export type CueLine = Run[];
export type Cue = { start: number; end: number; lines: CueLine[] };

/* ------------------------------------------------------------------------------ timing -- */

/** `[hh:]mm:ss.ttt` (WebVTT) or `hh:mm:ss,ttt` (SRT) → seconds, or null. */
export function parseTimestamp(s: string): number | null {
	const m = /^(?:(\d+):)?(\d{1,2}):(\d{1,2})(?:[.,](\d{1,3}))?$/.exec(s.trim());
	if (!m) return null;
	const [, h, mm, ss, frac] = m;
	const min = Number(mm);
	const sec = Number(ss);
	if (min > 59 || sec > 59) return null;
	const ms = frac ? Number(frac.padEnd(3, '0')) : 0;
	return Number(h ?? 0) * 3600 + min * 60 + sec + ms / 1000;
}

const TIMING = /^\s*(\S+)\s+-->\s+(\S+)/;

function parseTiming(line: string): { start: number; end: number } | null {
	const m = TIMING.exec(line);
	if (!m) return null;
	const start = parseTimestamp(m[1]);
	const end = parseTimestamp(m[2]);
	if (start == null || end == null || end <= start) return null;
	return { start, end };
}

/* ------------------------------------------------------------------------- cue text ----- */

const NAMED_ENTITIES: Record<string, string> = {
	amp: '&',
	lt: '<',
	gt: '>',
	quot: '"',
	apos: "'",
	nbsp: ' ',
	lrm: '‎',
	rlm: '‏'
};

/** Decodes the character references WebVTT (and HTML-ish SRT) files use. */
export function decodeEntities(s: string): string {
	if (!s.includes('&')) return s;
	return s.replace(/&(#x[0-9a-f]+|#\d+|[a-z]+);/gi, (all, ref: string) => {
		if (ref[0] === '#') {
			const code =
				ref[1] === 'x' || ref[1] === 'X' ? parseInt(ref.slice(2), 16) : Number(ref.slice(1));
			if (!Number.isFinite(code) || code <= 0 || code > 0x10ffff) return all;
			try {
				return String.fromCodePoint(code);
			} catch {
				return all;
			}
		}
		return NAMED_ENTITIES[ref.toLowerCase()] ?? all;
	});
}

type Style = 'i' | 'b' | 'u';
const STYLES = new Set<string>(['i', 'b', 'u']);

/**
 * Cue text → lines of styled runs. Keeps `<i> <b> <u>` (nesting and spanning line breaks),
 * strips every other tag, ASS override blocks (`{\an8}`) and decodes entities.
 */
export function parseCueText(text: string): CueLine[] {
	const lines: CueLine[] = [[]];
	const open: Style[] = [];
	const push = (raw: string) => {
		const parts = decodeEntities(raw).split('\n');
		parts.forEach((part, i) => {
			if (i > 0) lines.push([]);
			if (!part) return;
			const run: Run = { text: part };
			for (const s of open) run[s] = true;
			const line = lines[lines.length - 1];
			const last = line[line.length - 1];
			if (last && !!last.i === !!run.i && !!last.b === !!run.b && !!last.u === !!run.u)
				last.text += part;
			else line.push(run);
		});
	};
	const src = text.replace(/\r\n?/g, '\n').replace(/\{\\[^}]*\}/g, '');
	const re = /<\s*(\/?)\s*([a-zA-Z0-9]*)[^>]*>/g;
	let at = 0;
	for (let m = re.exec(src); m; m = re.exec(src)) {
		push(src.slice(at, m.index));
		at = m.index + m[0].length;
		const tag = m[2].toLowerCase();
		if (!STYLES.has(tag)) continue;
		const s = tag as Style;
		if (m[1]) {
			const i = open.lastIndexOf(s);
			if (i >= 0) open.splice(i, 1);
		} else open.push(s);
	}
	push(src.slice(at));
	// Trim runs of whitespace at the edges of each line; drop empty lines.
	return lines
		.map((line) => {
			const out = line.map((r) => ({ ...r }));
			if (out.length) {
				out[0].text = out[0].text.trimStart();
				out[out.length - 1].text = out[out.length - 1].text.trimEnd();
			}
			return out.filter((r) => r.text.length > 0);
		})
		.filter((line) => line.length > 0);
}

/** The plain text of a cue (tests, accessibility, previews). */
export function cueText(cue: Cue): string {
	return cue.lines.map((l) => l.map((r) => r.text).join('')).join('\n');
}

/* ---------------------------------------------------------------------------- parsers --- */

function normalise(text: string): string {
	return text.replace(/^\uFEFF/, '').replace(/\r\n?/g, '\n');
}

function byStart(a: Cue, b: Cue) {
	return a.start - b.start || a.end - b.end;
}

/**
 * WebVTT → cues. Lenient: the header line is optional, malformed blocks are skipped, hours are
 * optional, NOTE / STYLE / REGION blocks are ignored. Cues come back sorted by start.
 */
export function parseVtt(text: string): Cue[] {
	const cues: Cue[] = [];
	for (const block of normalise(text).split(/\n[ \t]*\n/)) {
		const lines = block.split('\n');
		while (lines.length && !lines[0].trim()) lines.shift();
		if (!lines.length) continue;
		const first = lines[0].trim();
		if (/^(WEBVTT|NOTE|STYLE|REGION)\b/.test(first) && !first.includes('-->')) continue;
		// An optional identifier line, then the timing line.
		const ti = lines[0].includes('-->') ? 0 : lines[1]?.includes('-->') ? 1 : -1;
		if (ti < 0) continue;
		const timing = parseTiming(lines[ti]);
		if (!timing) continue;
		const body = lines.slice(ti + 1).join('\n');
		const parsed = parseCueText(body);
		if (!parsed.length) continue;
		cues.push({ ...timing, lines: parsed });
	}
	return cues.sort(byStart);
}

/** SubRip (.srt) → cues. Same leniency; `<font>` and ASS override tags are stripped. */
export function parseSrt(text: string): Cue[] {
	// SRT and WebVTT cue blocks differ only in the decimal comma and the numeric identifier,
	// both of which the WebVTT parser above accepts.
	return parseVtt(text);
}

/** `.vtt` or `.srt` from a file name; null for anything else. */
export function textFormatOf(name: string): 'vtt' | 'srt' | null {
	const ext = name.toLowerCase().split('.').pop();
	return ext === 'vtt' ? 'vtt' : ext === 'srt' ? 'srt' : null;
}

/* ----------------------------------------------------------------------- active lookup -- */

/**
 * Cues sorted by start with a running maximum of their ends, so the cues active at a time are
 * found by one binary search plus a short walk back — overlapping cues included.
 */
export class CueIndex {
	readonly cues: Cue[];
	#maxEnd: Float64Array;

	constructor(cues: Cue[]) {
		this.cues = [...cues].sort(byStart);
		this.#maxEnd = new Float64Array(this.cues.length);
		let max = -Infinity;
		this.cues.forEach((c, i) => {
			max = Math.max(max, c.end);
			this.#maxEnd[i] = max;
		});
	}

	get size() {
		return this.cues.length;
	}

	/** Cues with start ≤ t < end, in start order. */
	at(t: number): Cue[] {
		const cues = this.cues;
		// Last cue with start <= t.
		let lo = 0;
		let hi = cues.length - 1;
		let idx = -1;
		while (lo <= hi) {
			const mid = (lo + hi) >> 1;
			if (cues[mid].start <= t) {
				idx = mid;
				lo = mid + 1;
			} else hi = mid - 1;
		}
		const out: Cue[] = [];
		for (let i = idx; i >= 0 && this.#maxEnd[i] > t; i--) {
			if (cues[i].end > t) out.push(cues[i]);
		}
		return out.reverse();
	}
}

/** The media time a cue is looked up at: `mediaTime − offset` (a positive offset delays cues). */
export function cueTime(mediaTime: number, offset: number): number {
	return mediaTime - offset;
}
