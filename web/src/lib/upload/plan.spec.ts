import { describe, expect, it } from 'vitest';
import { ApiError } from '../api/client';
import {
	MAX_CHUNK,
	SpeedMeter,
	backoffDelay,
	classifyError,
	etaSeconds,
	fileFingerprint,
	nextChunk
} from './plan';

describe('nextChunk', () => {
	it('plans fixed-size chunks and a short tail', () => {
		expect(nextChunk(0, 25, 10)).toEqual({ start: 0, end: 10 });
		expect(nextChunk(20, 25, 10)).toEqual({ start: 20, end: 25 });
		expect(nextChunk(25, 25, 10)).toBeNull();
	});
	it('continues from an unaligned offset (resume after a partial chunk)', () => {
		expect(nextChunk(13, 40, 10)).toEqual({ start: 13, end: 23 });
	});
	it('caps the chunk at the server maximum and defaults a missing size', () => {
		expect(nextChunk(0, 1e9, 1e9)!.end).toBe(MAX_CHUNK);
		expect(nextChunk(0, 1e9, 0)!.end).toBe(8 * 1024 * 1024);
	});
});

describe('backoffDelay', () => {
	it('doubles and caps', () => {
		const r = () => 0.5;
		expect([1, 2, 3, 4, 10].map((a) => backoffDelay(a, { random: r }))).toEqual([
			1000, 2000, 4000, 8000, 30000
		]);
	});
	it('jitters by ±20 %', () => {
		expect(backoffDelay(1, { random: () => 0 })).toBe(800);
		expect(backoffDelay(1, { random: () => 1 })).toBe(1200);
	});
});

describe('classifyError', () => {
	it('separates user aborts, conflicts, transient and permanent errors', () => {
		expect(classifyError(new ApiError(0, 'aborted', 'x')).kind).toBe('aborted');
		expect(classifyError(new ApiError(0, 'network', 'x')).kind).toBe('retry');
		expect(classifyError(new ApiError(503, 'internal', 'x')).kind).toBe('retry');
		expect(classifyError(new ApiError(429, 'rate_limited', 'x')).kind).toBe('retry');
		expect(classifyError(new ApiError(404, 'not_found', 'x')).kind).toBe('missing');
		expect(classifyError(new Error('boom')).kind).toBe('retry');
	});
	it('reads the conflict offset from the header', () => {
		const h = new Headers({ 'Upload-Offset': '4096' });
		expect(classifyError(new ApiError(409, 'conflict', 'mismatch', h))).toEqual({
			kind: 'conflict',
			offset: 4096
		});
	});
	it('keeps the server message for permanent errors', () => {
		expect(classifyError(new ApiError(413, 'too_large', 'Files may be at most 20 GB.'))).toEqual({
			kind: 'fatal',
			message: 'Files may be at most 20 GB.'
		});
		expect(classifyError(new ApiError(403, 'forbidden', ''))).toEqual({
			kind: 'fatal',
			message: 'You are not allowed to upload files.'
		});
		expect(classifyError(new ApiError(401, 'unauthorized', 'Sign in')).kind).toBe('fatal');
	});
});

describe('SpeedMeter', () => {
	it('smooths the rate and ignores samples that are too close', () => {
		const m = new SpeedMeter({ alpha: 0.5, minInterval: 100 });
		expect(m.sample(0, 0)).toBeNull();
		expect(m.sample(1000, 50)).toBeNull(); // too soon
		expect(m.sample(1000, 1000)).toBe(1000);
		expect(m.sample(4000, 2000)).toBe(2000); // instant 3000 → halfway
		expect(m.sample(4000, 3000)).toBe(1000); // stalled → decays
	});
	it('keeps the smoothed rate across a rebase', () => {
		const m = new SpeedMeter({ alpha: 1, minInterval: 0 });
		m.sample(0, 0);
		m.sample(500, 1000);
		m.rebase();
		expect(m.sample(10_000, 1500)).toBe(500);
		expect(m.sample(10_500, 2500)).toBe(500);
	});
});

describe('etaSeconds / fileFingerprint', () => {
	it('computes ETA only with a usable rate', () => {
		expect(etaSeconds(1000, 100)).toBe(10);
		expect(etaSeconds(1000, null)).toBeNull();
		expect(etaSeconds(1000, 0)).toBeNull();
	});
	it('identifies the same file in the same folder', () => {
		const f = { name: 'a.mp4', size: 3, lastModified: 7 };
		expect(fileFingerprint(f, null)).toBe(fileFingerprint({ ...f }, null));
		expect(fileFingerprint(f, null)).not.toBe(fileFingerprint(f, 'x'));
	});
});
