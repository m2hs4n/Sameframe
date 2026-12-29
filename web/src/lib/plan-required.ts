/**
 * `402 plan_required` (PRODUCTION §5.3): what the account's plan does not allow. Shown the same way
 * everywhere — a calm notice with a way to the plans — instead of a red error toast.
 * A private-mode server never answers 402, so none of this ever shows there.
 */
import { goto } from '$app/navigation';
import { ApiError, errorMessage } from './api/client';
import { isPlanLimit } from './billing/storage';
import { toast } from './ui/toast.svelte';

export const PLANS_HREF = '/billing';
export const PLAN_REQUIRED_FALLBACK = 'This needs a plan.';

export function isPlanRequired(e: unknown): e is ApiError {
	return e instanceof ApiError && (e.code === 'plan_required' || e.status === 402);
}

/** The sentence to show: the server's words, else a short default. */
export function planRequiredMessage(e: unknown): string {
	return (e instanceof ApiError && e.message) || PLAN_REQUIRED_FALLBACK;
}

const REPEAT_MS = 4000;
let last: { message: string; at: number } | null = null;

/**
 * Shows the plan notice: an info toast with "See plans". The same message within a few seconds
 * is shown once (several requests failing together must not stack up notices).
 * Returns false when it was suppressed as a repeat.
 */
export function showPlanRequired(e?: unknown, now = Date.now()): boolean {
	const message = planRequiredMessage(e);
	if (last && last.message === message && now - last.at < REPEAT_MS) return false;
	last = { message, at: now };
	toast.info(message, {
		duration: 8000,
		action: { label: 'See plans', onClick: () => void goto(PLANS_HREF) }
	});
	return true;
}

/**
 * The one way to report a failed API call in a toast: `402 plan_required` and
 * `413 quota_exceeded` become the plan notice, everything else an error toast with the
 * server's message.
 */
export function notifyError(e: unknown, fallback?: string): void {
	if (isPlanRequired(e) || isPlanLimit(e)) showPlanRequired(e);
	else toast.error(errorMessage(e, fallback));
}

/** For tests. */
export function resetPlanRequiredNotice() {
	last = null;
}
