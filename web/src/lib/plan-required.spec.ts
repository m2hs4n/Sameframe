import { beforeEach, describe, expect, it, vi } from 'vitest';

const goto = vi.fn<(...a: unknown[]) => void>();
vi.mock('$app/navigation', () => ({ goto: (...a: unknown[]) => goto(...a) }));

const { ApiError } = await import('./api/client');
const { toast } = await import('./ui/toast.svelte');
const pr = await import('./plan-required');

describe('plan_required', () => {
	beforeEach(() => {
		for (const t of [...toast.items]) toast.dismiss(t.id);
		pr.resetPlanRequiredNotice();
		goto.mockClear();
	});

	it('recognises 402 / plan_required and nothing else', () => {
		expect(pr.isPlanRequired(new ApiError(402, 'plan_required', 'Needs a plan'))).toBe(true);
		expect(pr.isPlanRequired(new ApiError(402, 'internal', ''))).toBe(true);
		expect(pr.isPlanRequired(new ApiError(403, 'limit_reached', 'Limit'))).toBe(false);
		expect(pr.isPlanRequired(new Error('x'))).toBe(false);
	});

	it('shows a calm notice with a way to the plans, not an error', () => {
		pr.notifyError(new ApiError(402, 'plan_required', 'Uploading needs a plan with storage.'));
		expect(toast.items).toHaveLength(1);
		const [t] = toast.items;
		expect(t.tone).toBe('info');
		expect(t.message).toBe('Uploading needs a plan with storage.');
		expect(t.action?.label).toBe('See plans');
		t.action!.onClick();
		expect(goto).toHaveBeenCalledWith('/billing');
	});

	it('uses a short default when the server sent no message', () => {
		pr.showPlanRequired(new ApiError(402, 'plan_required', ''));
		expect(toast.items[0].message).toBe(pr.PLAN_REQUIRED_FALLBACK);
	});

	it('shows the same notice only once within a few seconds', () => {
		const e = new ApiError(402, 'plan_required', 'Needs a plan');
		expect(pr.showPlanRequired(e, 1000)).toBe(true);
		expect(pr.showPlanRequired(e, 2000)).toBe(false);
		expect(toast.items).toHaveLength(1);
		expect(pr.showPlanRequired(e, 6000)).toBe(true);
	});

	it('other errors stay error toasts with the server message', () => {
		pr.notifyError(new ApiError(409, 'conflict', 'Already there.'));
		expect(toast.items[0]).toMatchObject({ tone: 'error', message: 'Already there.' });
	});
});
