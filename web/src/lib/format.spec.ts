import { describe, expect, it } from 'vitest';
import {
	formatBytes,
	formatDuration,
	formatEta,
	formatPercent,
	formatRelative,
	formatSpeed,
	initials,
	plural
} from './format';

describe('formatBytes', () => {
	it('formats small values in bytes', () => {
		expect(formatBytes(0)).toBe('0 B');
		expect(formatBytes(512)).toBe('512 B');
	});
	it('uses one decimal below 10 units', () => {
		expect(formatBytes(1536)).toBe('1.5 KB');
		expect(formatBytes(1.4 * 1024 ** 3)).toBe('1.4 GB');
		expect(formatBytes(5 * 1024 ** 2)).toBe('5 MB');
	});
	it('drops decimals from 10 units up', () => {
		expect(formatBytes(734 * 1024 ** 2)).toBe('734 MB');
		expect(formatBytes(12.6 * 1024 ** 3)).toBe('13 GB');
	});
	it('never shows 1024 of a unit', () => {
		expect(formatBytes(1024 * 1024 - 1)).toBe('1 MB');
	});
	it('handles bad input', () => {
		expect(formatBytes(null)).toBe('–');
		expect(formatBytes(-1)).toBe('–');
		expect(formatBytes(Number.NaN)).toBe('–');
	});
	it('formats speeds', () => {
		expect(formatSpeed(3.1 * 1024 ** 2)).toBe('3.1 MB/s');
		expect(formatSpeed(null)).toBe('–');
	});
});

describe('formatDuration', () => {
	it('formats hours, minutes and seconds', () => {
		expect(formatDuration(6130)).toBe('1:42:10');
		expect(formatDuration(724)).toBe('12:04');
		expect(formatDuration(5)).toBe('0:05');
		expect(formatDuration(0)).toBe('0:00');
		expect(formatDuration(3600)).toBe('1:00:00');
	});
	it('floors fractional seconds and clamps negatives', () => {
		expect(formatDuration(59.99)).toBe('0:59');
		expect(formatDuration(-3)).toBe('0:00');
	});
	it('handles unknown durations', () => {
		expect(formatDuration(null)).toBe('–:––');
		expect(formatDuration(Number.POSITIVE_INFINITY)).toBe('–:––');
	});
});

describe('formatRelative', () => {
	const now = new Date(2026, 2, 12, 15, 0, 0).getTime();
	it('says just now for the last 45 s', () => {
		expect(formatRelative(now - 10_000, now)).toBe('just now');
		expect(formatRelative(now + 10_000, now)).toBe('just now');
	});
	it('uses minutes under an hour', () => {
		expect(formatRelative(now - 3 * 60_000, now)).toBe('3 min ago');
		expect(formatRelative(now + 5 * 60_000, now)).toBe('in 5 min');
		expect(formatRelative(now - 50_000, now)).toBe('1 min ago');
	});
	it('uses hours on the same day', () => {
		expect(formatRelative(now - 2 * 3600_000, now)).toBe('2 h ago');
		expect(formatRelative(now + 3 * 3600_000, now)).toBe('in 3 h');
	});
	it('uses calendar days', () => {
		const yesterdayEvening = new Date(2026, 2, 11, 9, 0).getTime();
		expect(formatRelative(yesterdayEvening, now)).toBe('yesterday');
		expect(formatRelative(new Date(2026, 2, 8, 12, 0).getTime(), now)).toBe('4 days ago');
		expect(formatRelative(new Date(2026, 2, 13, 12, 0).getTime(), now)).toBe('tomorrow');
		expect(formatRelative(new Date(2026, 2, 15, 12, 0).getTime(), now)).toBe('in 3 days');
	});
	it('falls back to a date', () => {
		const old = new Date(2026, 0, 2, 12, 0).getTime();
		expect(formatRelative(old, now)).toMatch(/2/);
		expect(formatRelative(old, now)).not.toMatch(/2026/);
		expect(formatRelative(new Date(2024, 0, 2).getTime(), now)).toMatch(/2024/);
	});
	it('handles null', () => {
		expect(formatRelative(null, now)).toBe('never');
	});
});

describe('misc', () => {
	it('formats ETA', () => {
		expect(formatEta(30)).toBe('less than a minute left');
		expect(formatEta(120)).toBe('2 min left');
		expect(formatEta(3900)).toBe('1 h 5 min left');
		expect(formatEta(7200)).toBe('2 h left');
		expect(formatEta(null)).toBe('');
	});
	it('formats percent', () => {
		expect(formatPercent(0.423)).toBe('42%');
		expect(formatPercent(1.2)).toBe('100%');
	});
	it('computes initials', () => {
		expect(initials('Ava Stone')).toBe('AS');
		expect(initials('sam')).toBe('S');
		expect(initials('mary_jane.doe')).toBe('MD');
		expect(initials('  ')).toBe('?');
		expect(initials('Élodie Ünal')).toBe('ÉÜ');
	});
	it('pluralises', () => {
		expect(plural(1, 'file')).toBe('1 file');
		expect(plural(3, 'file')).toBe('3 files');
	});
});
