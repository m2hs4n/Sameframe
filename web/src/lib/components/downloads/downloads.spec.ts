import { describe, expect, it } from 'vitest';
import type { DownloadJob } from '../../api/types';
import {
	checkUrl,
	defaultLater,
	fromLocalInput,
	jobActions,
	progressLine,
	toLocalInput,
	upsertJob
} from './downloads';

const job = (over: Partial<DownloadJob>): DownloadJob => ({
	id: 'j',
	url: 'https://example.com/v',
	title: null,
	thumbnail: null,
	folderId: null,
	quality: '1080',
	subtitles: true,
	status: 'queued',
	progress: 0,
	speed: null,
	eta: null,
	error: null,
	fileId: null,
	startAt: null,
	createdBy: null,
	createdAt: 0,
	startedAt: null,
	finishedAt: null,
	...over
});

describe('jobActions', () => {
	it('offers what the server accepts in each state', () => {
		expect(jobActions(job({ status: 'held' }))).toEqual(['start', 'remove']);
		expect(jobActions(job({ status: 'scheduled' }))).toEqual(['start', 'cancel', 'remove']);
		expect(jobActions(job({ status: 'downloading' }))).toEqual(['cancel']);
		expect(jobActions(job({ status: 'processing' }))).toEqual([]);
		expect(jobActions(job({ status: 'completed', fileId: 'f' }))).toEqual([
			'open',
			'watch',
			'remove'
		]);
		expect(jobActions(job({ status: 'failed' }))).toEqual(['retry', 'remove']);
	});
});

describe('progressLine', () => {
	it('formats percent, speed and time left', () => {
		expect(
			progressLine(
				job({ status: 'downloading', progress: 0.423, speed: 3.1 * 1024 ** 2, eta: 125 })
			)
		).toBe('42% · 3.1 MB/s · 2 min left');
		expect(progressLine(job({ status: 'downloading', progress: 0.1 }))).toBe('10%');
	});
});

describe('upsertJob', () => {
	it('inserts newest first and replaces in place', () => {
		const a = job({ id: 'a', createdAt: 1 });
		const b = job({ id: 'b', createdAt: 2 });
		expect(upsertJob([a], b).map((j) => j.id)).toEqual(['b', 'a']);
		expect(upsertJob([b, a], { ...a, progress: 0.5 })[1].progress).toBe(0.5);
	});
});

describe('urls and times', () => {
	it('accepts only http(s) links', () => {
		expect(checkUrl('https://youtu.be/x')).toBeNull();
		expect(checkUrl('ftp://x')).toMatch(/http/);
		expect(checkUrl('not a url')).toMatch(/http/);
		expect(checkUrl('')).toBeTruthy();
	});
	it('round-trips datetime-local values', () => {
		const ts = new Date(2026, 11, 15, 23, 30).getTime();
		expect(toLocalInput(ts)).toBe('2026-12-15T23:30');
		expect(fromLocalInput('2026-12-15T23:30')).toBe(ts);
		expect(fromLocalInput('')).toBeNull();
	});
	it('defaults "Later" to a half hour at least 30 min ahead', () => {
		const now = new Date(2026, 0, 1, 10, 10).getTime();
		expect(defaultLater(now)).toBe(new Date(2026, 0, 1, 11, 0).getTime());
	});
});
