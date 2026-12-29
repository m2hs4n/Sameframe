import { describe, expect, it } from 'vitest';
import { ApiError } from '../api/client';
import type { Account, Subscription } from '../api/types';
import { classifyError } from '../upload/plan';
import { isPlanLimit, storageState } from './storage';

const NOW = 1_800_000_000_000;
const account = (
	storageBytes: number,
	used: number,
	sub: Partial<Subscription> | null = {}
): Pick<Account, 'limits' | 'subscription' | 'usage'> => {
	const limits = {
		storageBytes,
		maxViewers: 2,
		maxRooms: 1,
		downloads: false,
		calls: false,
		publicLinks: false
	};
	return {
		limits,
		usage: { storageBytes: used, rooms: 0 },
		subscription: sub && {
			planId: 'p',
			planName: 'P',
			limits,
			startedAt: 0,
			expiresAt: NOW + 1000,
			active: true,
			...sub
		}
	};
};

describe('storageState', () => {
	const kind = (a: Parameters<typeof storageState>[0]) => storageState(a, NOW).kind;

	it('has nothing to say without limits', () => {
		expect(kind(null)).toBe('unlimited');
		expect(kind({ ...account(0, 0), limits: null })).toBe('unlimited');
		expect(storageState(null).reason).toBeNull();
	});
	it('tells room, full, streaming and no plan apart', () => {
		expect(kind(account(100, 99))).toBe('ok');
		expect(kind(account(100, 100))).toBe('full');
		expect(kind(account(100, 140))).toBe('full');
		expect(kind(account(0, 0))).toBe('streaming');
		expect(kind(account(0, 0, null))).toBe('no-plan');
		expect(kind(account(100, 5, { expiresAt: NOW - 1, active: false }))).toBe('no-plan');
	});
	it('gives a reason exactly when nothing can be added', () => {
		expect(storageState(account(100, 1), NOW).reason).toBeNull();
		for (const a of [account(100, 100), account(0, 0), account(0, 0, null)]) {
			expect(storageState(a, NOW).reason).toBeTruthy();
		}
	});
});

describe('plan limits in uploads', () => {
	it('marks 402 and quota_exceeded, not a file that is too large for the server', () => {
		const quota = new ApiError(413, 'quota_exceeded', 'Not enough storage.');
		expect(isPlanLimit(quota)).toBe(true);
		expect(classifyError(quota)).toEqual({
			kind: 'fatal',
			message: 'Not enough storage.',
			planLimit: true
		});
		expect(isPlanLimit(new ApiError(402, 'plan_required', ''))).toBe(true);
		expect(isPlanLimit(new ApiError(413, 'too_large', ''))).toBe(false);
	});
});
