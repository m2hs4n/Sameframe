/**
 * What a pricing card says and offers (PRODUCTION §12.1, §12.3). Pure, so the landing page, the
 * billing page and the admin preview agree.
 */
import type { Account, Limits, Plan, SiteInfo, Subscription } from '../api/types';
import { formatDuration, formatPlanPrice, formatStorageMb } from './price';

/** The generated lines of a plan, then its own perks. */
export function planLines(plan: Plan): string[] {
	const lines = [
		plan.storageMb > 0 ? `${formatStorageMb(plan.storageMb)} of storage` : 'Streaming only',
		plan.maxViewers === 1 ? 'One person in a room' : `Up to ${plan.maxViewers} people in a room`,
		plan.maxRooms === 1 ? '1 room' : `${plan.maxRooms} rooms`
	];
	if (plan.downloads) lines.push('Download from links into your library');
	if (plan.calls) lines.push('Voice and video calls');
	if (plan.publicLinks) lines.push('Public links: friends join without an account');
	return [...lines, ...plan.perks.filter((p) => p.trim())];
}

/** What a set of limits includes, for "your plan" summaries. */
export function limitLines(l: Limits): string[] {
	const lines = [
		l.storageBytes > 0
			? `${formatStorageMb(l.storageBytes / (1024 * 1024))} of storage`
			: 'Streaming only',
		l.maxViewers === 1 ? 'One person in a room' : `Up to ${l.maxViewers} people in a room`,
		l.maxRooms === 1 ? '1 room' : `${l.maxRooms} rooms`
	];
	if (l.downloads) lines.push('Downloads');
	if (l.calls) lines.push('Calls');
	if (l.publicLinks) lines.push('Public links');
	return lines;
}

/** Active at `now` — the flag from the server, re-checked against the clock. */
export function isSubscriptionActive(s: Subscription | null | undefined, now = Date.now()) {
	return !!s && s.active && (s.expiresAt === null || s.expiresAt > now);
}

export type PlanActionKind =
	/** signed out, paid plan → sign up */
	| 'get-started'
	/** a free plan nobody holds now */
	| 'start-free'
	/** a paid plan, no active plan */
	| 'buy'
	/** the active plan and nothing to add (free, or never ends) */
	| 'current'
	/** the active (or last, expired) plan again: one more period */
	| 'renew'
	/** another plan while one is active: replaces it */
	| 'switch';

export type PlanAction = {
	kind: PlanActionKind;
	label: string;
	/** Not clickable; `reason` says why (DESIGN §1.4). */
	disabled: boolean;
	reason: string | null;
	/** Must be confirmed before buying (a switch loses the time left). */
	warning: string | null;
	/** One muted line under the button, e.g. "Adds 30 days". */
	note: string | null;
};

export type PlanActionContext = {
	/** null = signed out (landing page) */
	account: Pick<Account, 'subscription'> | null;
	payments: SiteInfo['payments'];
	now?: number;
};

const act = (kind: PlanActionKind, label: string, extra: Partial<PlanAction> = {}): PlanAction => ({
	kind,
	label,
	disabled: false,
	reason: null,
	warning: null,
	note: null,
	...extra
});

/** The button of one plan card for this visitor. */
export function planAction(plan: Plan, ctx: PlanActionContext): PlanAction {
	const free = plan.priceMinor <= 0;
	if (!ctx.account)
		return free ? act('start-free', 'Start free') : act('get-started', 'Get started');

	const now = ctx.now ?? Date.now();
	const sub = ctx.account.subscription;
	const active = isSubscriptionActive(sub, now);
	const same = !!sub && sub.planId !== null && sub.planId === plan.id;

	let a: PlanAction;
	if (active && same) {
		if (free || sub?.expiresAt === null) {
			return act('current', 'Current plan', {
				disabled: true,
				reason:
					free && sub?.expiresAt !== null ? 'A free plan can be taken again once it ends.' : null
			});
		}
		a = act('renew', 'Renew', { note: `Adds ${formatDuration(plan.periodDays)} to your plan` });
		if (!plan.periodDays) a.note = 'Your plan will not end';
	} else if (active) {
		a = act('switch', free ? 'Switch to free' : 'Switch', {
			warning:
				`${plan.name} replaces your ${sub!.planName} plan right away. ` +
				'Time left on it is not carried over.'
		});
	} else if (same) {
		a = act('renew', free ? 'Start free again' : 'Renew');
	} else {
		a = free ? act('start-free', 'Start free') : act('buy', 'Choose plan');
	}

	if (!free && !ctx.payments.manual && !ctx.payments.stripe) {
		a.disabled = true;
		a.reason = 'Buying is not open right now. If you have a code, redeem it below.';
	}
	return a;
}

/** "Get started" or the price, for an accessible name: "Choose Pro, $5 / 30 days". */
export function planActionLabel(plan: Plan, action: PlanAction): string {
	return `${action.label}: ${plan.name}, ${formatPlanPrice(plan)}`;
}
