/**
 * Text decoding for subtitle files opened from the viewer's device (never uploaded).
 *
 * Subtitle files in the wild are often not UTF-8: Windows-1256 is the normal case for Persian
 * and Arabic. Order: a byte-order mark → strict UTF-8 → Windows-1256 when the bytes are not
 * UTF-8 and the viewer's languages or the film's other tracks suggest Arabic script → else
 * Windows-1252. The viewer can pick another encoding in the CC menu.
 */

/** Languages written in Arabic script (primary subtags). */
const ARABIC_SCRIPT = new Set([
	'ar',
	'fa',
	'ur',
	'ps',
	'ckb',
	'ku',
	'sd',
	'ug',
	'prs',
	'pnb',
	'bal'
]);

/** True when any of these language tags is usually written in Arabic script. */
export function suggestsArabicScript(tags: Iterable<string | null | undefined>): boolean {
	for (const tag of tags) {
		if (!tag) continue;
		const lower = tag.toLowerCase();
		if (lower.includes('-arab')) return true;
		if (ARABIC_SCRIPT.has(lower.split(/[-_]/)[0])) return true;
	}
	return false;
}

export type Decoded = { text: string; encoding: string };

function bomEncoding(b: Uint8Array): { encoding: string; skip: number } | null {
	if (b[0] === 0xef && b[1] === 0xbb && b[2] === 0xbf) return { encoding: 'UTF-8', skip: 3 };
	if (b[0] === 0xff && b[1] === 0xfe) return { encoding: 'UTF-16LE', skip: 2 };
	if (b[0] === 0xfe && b[1] === 0xff) return { encoding: 'UTF-16BE', skip: 2 };
	return null;
}

/** The encoding `decodeSubtitle` picks for these bytes (without decoding twice). */
export function detectEncoding(bytes: Uint8Array, arabicScript: boolean): string {
	const bom = bomEncoding(bytes);
	if (bom) return bom.encoding;
	try {
		new TextDecoder('utf-8', { fatal: true }).decode(bytes);
		return 'UTF-8';
	} catch {
		return arabicScript ? 'windows-1256' : 'windows-1252';
	}
}

/**
 * Decodes subtitle bytes. `forced` (an Encoding Standard label) overrides the detection;
 * an unknown label falls back to the detection.
 */
export function decodeSubtitle(
	bytes: Uint8Array,
	opts: { arabicScript: boolean; forced?: string | null }
): Decoded {
	let encoding = opts.forced || detectEncoding(bytes, opts.arabicScript);
	let decoder: TextDecoder;
	try {
		decoder = new TextDecoder(encoding);
	} catch {
		encoding = detectEncoding(bytes, opts.arabicScript);
		decoder = new TextDecoder(encoding);
	}
	const bom = bomEncoding(bytes);
	// TextDecoder strips a BOM of its own encoding; strip it by hand for a forced other one.
	const body =
		bom && bom.encoding.toLowerCase() !== decoder.encoding ? bytes.subarray(bom.skip) : bytes;
	return { text: decoder.decode(body).replace(/^\uFEFF/, ''), encoding };
}

/** Encodings offered when the text looks wrong (DESIGN §9.2: common choices first). */
export const ENCODINGS: { value: string; label: string }[] = [
	{ value: 'UTF-8', label: 'UTF-8' },
	{ value: 'windows-1256', label: 'Windows-1256 (Arabic, Persian)' },
	{ value: 'windows-1252', label: 'Windows-1252 (Western)' },
	{ value: 'windows-1251', label: 'Windows-1251 (Cyrillic)' },
	{ value: 'windows-1254', label: 'Windows-1254 (Turkish)' },
	{ value: 'GBK', label: 'GBK (Chinese, simplified)' },
	{ value: 'Big5', label: 'Big5 (Chinese, traditional)' },
	{ value: 'Shift_JIS', label: 'Shift_JIS (Japanese)' },
	{ value: 'EUC-KR', label: 'EUC-KR (Korean)' },
	{ value: 'ISO-8859-2', label: 'ISO-8859-2 (Central European)' }
];

/**
 * The `ENCODINGS` entry for a detected / returned name (case-insensitive, aliases folded), so a
 * picker shows the right choice; unknown names are added as they come.
 */
export function encodingOptions(current: string | null): { value: string; label: string }[] {
	if (!current || ENCODINGS.some((e) => sameEncoding(e.value, current))) return ENCODINGS;
	return [...ENCODINGS, { value: current, label: current }];
}

/** Whether two encoding labels name the same encoding (`utf-8` = `UTF-8`, `gbk` = `GBK`). */
export function sameEncoding(a: string, b: string): boolean {
	if (a.toLowerCase() === b.toLowerCase()) return true;
	try {
		return new TextDecoder(a).encoding === new TextDecoder(b).encoding;
	} catch {
		return false;
	}
}

/** The `ENCODINGS` value equal to `name`, else `name` itself. */
export function encodingValue(name: string): string {
	return ENCODINGS.find((e) => sameEncoding(e.value, name))?.value ?? name;
}
