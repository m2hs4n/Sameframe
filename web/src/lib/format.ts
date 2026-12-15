/**
 * Formatting helpers (DESIGN §7): sizes as `1.4 GB`, durations as `1:42:10`,
 * relative times as `3 min ago` with the absolute time in a tooltip.
 */

const BYTE_UNITS = ['B', 'KB', 'MB', 'GB', 'TB', 'PB'];

/** `1.4 GB` — binary multiples (1 KB = 1024 B), one decimal below 10 units, none above. */
export function formatBytes(bytes: number | null | undefined): string {
	if (bytes == null || !Number.isFinite(bytes) || bytes < 0) return '–';
	if (bytes < 1024) return `${Math.round(bytes)} B`;
	let value = bytes;
	let unit = 0;
	while (value >= 1024 && unit < BYTE_UNITS.length - 1) {
		value /= 1024;
		unit++;
	}
	// Avoid "1024 KB": rounding can push a value up to the next unit.
	const decimals = value < 10 ? 1 : 0;
	let rounded = Number(value.toFixed(decimals));
	if (rounded >= 1024 && unit < BYTE_UNITS.length - 1) {
		rounded = 1;
		unit++;
	}
	const text = decimals && !Number.isInteger(rounded) ? rounded.toFixed(1) : String(rounded);
	return `${text} ${BYTE_UNITS[unit]}`;
}

/** `3.1 MB/s` */
export function formatSpeed(bytesPerSecond: number | null | undefined): string {
	if (bytesPerSecond == null || !Number.isFinite(bytesPerSecond)) return '–';
	return `${formatBytes(bytesPerSecond)}/s`;
}

/** `1:42:10`, `12:04`, `0:05`. Unknown → `–:––`. Negative values clamp to 0. */
export function formatDuration(seconds: number | null | undefined): string {
	if (seconds == null || !Number.isFinite(seconds)) return '–:––';
	const total = Math.max(0, Math.floor(seconds));
	const h = Math.floor(total / 3600);
	const m = Math.floor((total % 3600) / 60);
	const s = total % 60;
	const ss = String(s).padStart(2, '0');
	return h > 0 ? `${h}:${String(m).padStart(2, '0')}:${ss}` : `${m}:${ss}`;
}

/** `2 min left`, `1 h 5 min left`, `less than a minute left`. */
export function formatEta(seconds: number | null | undefined): string {
	if (seconds == null || !Number.isFinite(seconds) || seconds < 0) return '';
	if (seconds < 60) return 'less than a minute left';
	const mins = Math.round(seconds / 60);
	if (mins < 60) return `${mins} min left`;
	const h = Math.floor(mins / 60);
	const m = mins % 60;
	return m ? `${h} h ${m} min left` : `${h} h left`;
}

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

function startOfDay(ts: number): number {
	const d = new Date(ts);
	d.setHours(0, 0, 0, 0);
	return d.getTime();
}

/** Calendar-day difference (local time): 0 = same day, 1 = `ts` is tomorrow, -1 = yesterday. */
function dayDiff(ts: number, now: number): number {
	return Math.round((startOfDay(ts) - startOfDay(now)) / DAY);
}

const timeFmt = () => new Intl.DateTimeFormat(undefined, { hour: '2-digit', minute: '2-digit' });

/**
 * `just now`, `3 min ago`, `2 h ago`, `yesterday`, `4 days ago`, `12 Mar`, `12 Mar 2024`;
 * future times: `in 3 min`, `in 2 h`, `tomorrow`, `in 4 days`.
 */
export function formatRelative(ts: number | null | undefined, now: number = Date.now()): string {
	if (ts == null || !Number.isFinite(ts)) return 'never';
	const diff = now - ts;
	const abs = Math.abs(diff);
	const future = diff < 0;

	if (abs < 45_000) return 'just now';
	if (abs < HOUR) {
		const n = Math.max(1, Math.round(abs / MINUTE));
		return future ? `in ${n} min` : `${n} min ago`;
	}
	const days = dayDiff(ts, now);
	if (abs < 12 * HOUR || days === 0) {
		const n = Math.max(1, Math.round(abs / HOUR));
		return future ? `in ${n} h` : `${n} h ago`;
	}
	if (days === -1) return 'yesterday';
	if (days === 1) return 'tomorrow';
	if (days < 0 && days > -7) return `${-days} days ago`;
	if (days > 0 && days < 7) return `in ${days} days`;

	const sameYear = new Date(ts).getFullYear() === new Date(now).getFullYear();
	return new Intl.DateTimeFormat(undefined, {
		day: 'numeric',
		month: 'short',
		year: sameYear ? undefined : 'numeric'
	}).format(ts);
}

/** Full date and time for tooltips: `Tue, 12 Mar 2024, 23:30`. */
export function formatAbsolute(ts: number | null | undefined): string {
	if (ts == null || !Number.isFinite(ts)) return '';
	return new Intl.DateTimeFormat(undefined, {
		weekday: 'short',
		day: 'numeric',
		month: 'short',
		year: 'numeric',
		hour: '2-digit',
		minute: '2-digit'
	}).format(ts);
}

/** `today 23:30`, `tomorrow 08:00`, `yesterday 21:10`, `Mon 12 Mar 23:30` (e.g. "Starts …"). */
export function formatDayTime(ts: number, now: number = Date.now()): string {
	const time = timeFmt().format(ts);
	const days = dayDiff(ts, now);
	if (days === 0) return `today ${time}`;
	if (days === 1) return `tomorrow ${time}`;
	if (days === -1) return `yesterday ${time}`;
	const sameYear = new Date(ts).getFullYear() === new Date(now).getFullYear();
	const date = new Intl.DateTimeFormat(undefined, {
		weekday: 'short',
		day: 'numeric',
		month: 'short',
		year: sameYear ? undefined : 'numeric'
	}).format(ts);
	return `${date} ${time}`;
}

/** `42%` from a 0…1 fraction. */
export function formatPercent(fraction: number | null | undefined): string {
	if (fraction == null || !Number.isFinite(fraction)) return '–';
	return `${Math.floor(Math.min(1, Math.max(0, fraction)) * 100)}%`;
}

/** Up to two initials from a display name: `Ava Stone` → `AS`, `sam` → `S`. */
export function initials(name: string | null | undefined): string {
	const words = (name ?? '')
		.trim()
		.split(/[\s._-]+/u)
		.filter(Boolean);
	if (words.length === 0) return '?';
	const first = Array.from(words[0])[0] ?? '';
	const last = words.length > 1 ? (Array.from(words[words.length - 1])[0] ?? '') : '';
	return (first + last).toUpperCase();
}

/** `1 file`, `3 files` */
export function plural(n: number, one: string, many = `${one}s`): string {
	return `${n} ${n === 1 ? one : many}`;
}
