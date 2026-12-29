/** Whether the library can take more, and why not (PRODUCTION §5.1, §12.3). Pure. */
import { ApiError } from '../api/client';
import type { Account } from '../api/types';
import { isSubscriptionActive } from './plans';

export type StorageState = {
	/**
	 * - `unlimited`: private mode, admins, or not known yet — nothing to show
	 * - `ok` / `full`: a plan with storage
	 * - `streaming`: an active plan without storage
	 * - `no-plan`: nothing can be added; files from an earlier plan stay
	 */
	kind: 'unlimited' | 'ok' | 'full' | 'streaming' | 'no-plan';
	used: number;
	/** 0 when there is no bar to draw. */
	total: number;
	/** Why nothing can be added; null = something can. */
	reason: string | null;
};

export function storageState(
	account: Pick<Account, 'limits' | 'subscription' | 'usage'> | null,
	now = Date.now()
): StorageState {
	if (!account || account.limits === null) {
		return { kind: 'unlimited', used: 0, total: 0, reason: null };
	}
	const used = Math.max(0, account.usage.storageBytes);
	if (!isSubscriptionActive(account.subscription, now)) {
		return {
			kind: 'no-plan',
			used,
			total: 0,
			reason: account.subscription
				? 'Your plan ended. Renew it to add files again.'
				: 'Adding files needs a plan with storage.'
		};
	}
	const total = account.limits.storageBytes;
	if (total <= 0) {
		return {
			kind: 'streaming',
			used,
			total: 0,
			reason: 'Your plan is streaming only. Files need a plan with storage.'
		};
	}
	if (used >= total) {
		return {
			kind: 'full',
			used,
			total,
			reason: 'Your storage is full. Delete something or choose a bigger plan.'
		};
	}
	return { kind: 'ok', used, total, reason: null };
}

/** A refusal that a (bigger) plan would lift: shown calmly, with the way to the plans. */
export function isPlanLimit(e: unknown): boolean {
	return (
		e instanceof ApiError &&
		(e.status === 402 || e.code === 'plan_required' || e.code === 'quota_exceeded')
	);
}
