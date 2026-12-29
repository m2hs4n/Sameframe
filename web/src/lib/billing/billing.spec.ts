import { describe, expect, it } from 'vitest';
import type { Order, Plan, Subscription } from '../api/types';
import {
	currencyDigits,
	formatMoney,
	formatPeriod,
	formatPlanPrice,
	formatStorageMb,
	formatUsage,
	majorToMinor,
	minorToMajor,
	planPrice,
	timeLeft
} from './price';
import { isSubscriptionActive, planAction, planLines } from './plans';
import { pendingOrder, pollOrder, returnParam } from './orders';

const plan = (over: Partial<Plan> = {}): Plan => ({
	id: 'p_pro',
	name: 'Pro',
	description: '',
	perks: [],
	priceMinor: 500,
	currency: 'USD',
	periodDays: 30,
	storageMb: 2048,
	maxViewers: 5,
	maxRooms: 3,
	downloads: false,
	calls: true,
	publicLinks: false,
	visible: true,
	highlight: false,
	sort: 0,
	createdAt: 0,
	...over
});

const NOW = 1_800_000_000_000;
const DAY = 86_400_000;

const sub = (over: Partial<Subscription> = {}): Subscription => ({
	planId: 'p_pro',
	planName: 'Pro',
	limits: {
		storageBytes: 0,
		maxViewers: 5,
		maxRooms: 3,
		downloads: false,
		calls: true,
		publicLinks: false
	},
	startedAt: NOW - 10 * DAY,
	expiresAt: NOW + 20 * DAY,
	active: true,
	...over
});

const both = { manual: true, stripe: true };

/** Intl separates with no-break spaces; compare with plain ones. */
const money = (minor: number, currency: string, locale: string) =>
	formatMoney(minor, currency, locale).replace(/[\u00a0\u202f]/g, ' ');

describe('currency digits and conversion', () => {
	it('reads the fraction digits from Intl: 0, 2 and 3', () => {
		expect(currencyDigits('JPY')).toBe(0);
		expect(currencyDigits('USD')).toBe(2);
		expect(currencyDigits('eur')).toBe(2);
		expect(currencyDigits('KWD')).toBe(3);
		expect(currencyDigits('BHD')).toBe(3);
	});
	it('falls back to 2 digits for an unknown code', () => {
		expect(currencyDigits('NOPE')).toBe(2);
	});
	it('converts minor ↔ major units with those digits', () => {
		expect(minorToMajor(1250, 'USD')).toBe(12.5);
		expect(minorToMajor(500, 'JPY')).toBe(500);
		expect(minorToMajor(1500, 'KWD')).toBe(1.5);
		expect(majorToMinor(12.5, 'USD')).toBe(1250);
		expect(majorToMinor(0.1 + 0.2, 'USD')).toBe(30);
		expect(majorToMinor(500, 'JPY')).toBe(500);
		expect(majorToMinor(1.234, 'KWD')).toBe(1234);
	});
});

describe('formatMoney', () => {
	it('drops the decimals of whole amounts', () => {
		expect(money(500, 'USD', 'en-US')).toBe('$5');
		expect(money(900, 'EUR', 'en-US')).toBe('€9');
	});
	it('shows all digits of a fractional amount', () => {
		expect(money(450, 'USD', 'en-US')).toBe('$4.50');
		expect(money(1250, 'KWD', 'en-US')).toBe('KWD 1.250');
	});
	it('handles zero-digit currencies', () => {
		expect(money(500, 'JPY', 'en-US')).toBe('¥500');
		expect(money(1_500_000, 'IRR', 'en-US')).toBe('IRR 1,500,000');
	});
	it('follows the locale', () => {
		expect(money(450, 'EUR', 'de-DE')).toBe('4,50 €');
	});
	it('survives an unknown currency code', () => {
		expect(money(1250, 'XYZW', 'en-US')).toBe('12.50 XYZW');
		expect(money(1200, 'XYZW', 'en-US')).toBe('12 XYZW');
	});
});

describe('periods', () => {
	it('words the period after a price', () => {
		expect(formatPeriod(30)).toBe('/ 30 days');
		expect(formatPeriod(1)).toBe('/ day');
		expect(formatPeriod(365)).toBe('/ year');
		expect(formatPeriod(730)).toBe('/ 2 years');
		expect(formatPeriod(0)).toBe('once');
	});
	it('prices a plan: paid, once, free, free for a while', () => {
		expect(formatPlanPrice(plan(), 'en-US')).toBe('$5 / 30 days');
		expect(formatPlanPrice(plan({ periodDays: 0, priceMinor: 5000 }), 'en-US')).toBe('$50 once');
		expect(formatPlanPrice(plan({ priceMinor: 0, periodDays: 0 }))).toBe('Free');
		expect(formatPlanPrice(plan({ priceMinor: 0, periodDays: 7 }))).toBe('Free for 7 days');
		expect(planPrice(plan({ priceMinor: 0 })).free).toBe(true);
		expect(planPrice(plan({ currency: 'JPY', priceMinor: 980, periodDays: 365 }), 'en-US')).toEqual(
			{
				amount: '¥980',
				period: '/ year',
				free: false
			}
		);
	});
});

describe('storage', () => {
	it('formats plan storage in binary units', () => {
		expect(formatStorageMb(2048)).toBe('2 GB');
		expect(formatStorageMb(500)).toBe('500 MB');
		expect(formatStorageMb(1536 * 1024)).toBe('1.5 TB');
		expect(formatStorageMb(0)).toBe('No storage');
	});
	it('formats usage against a total', () => {
		expect(formatUsage(1.2 * 1024 ** 3, 2 * 1024 ** 3)).toBe('1.2 GB of 2 GB');
		expect(formatUsage(0, 1024 ** 3)).toBe('0 B of 1 GB');
	});
});

describe('timeLeft', () => {
	it('counts whole days', () => {
		expect(timeLeft(NOW + 18.5 * DAY, NOW)).toBe('18 days left');
		expect(timeLeft(NOW + DAY, NOW)).toBe('1 day left');
		expect(timeLeft(NOW + 3_600_000, NOW)).toBe('less than a day left');
	});
});

describe('planLines', () => {
	it('lists the generated lines, then the perks', () => {
		expect(
			planLines(plan({ downloads: true, publicLinks: true, perks: ['Priority support', ' '] }))
		).toEqual([
			'2 GB of storage',
			'Up to 5 people in a room',
			'3 rooms',
			'Download from links into your library',
			'Voice and video calls',
			'Public links: friends join without an account',
			'Priority support'
		]);
	});
	it('says streaming only without storage, and singulars', () => {
		expect(planLines(plan({ storageMb: 0, maxViewers: 1, maxRooms: 1, calls: false }))).toEqual([
			'Streaming only',
			'One person in a room',
			'1 room'
		]);
	});
});

describe('planAction', () => {
	const ctx = (subscription: Subscription | null, payments = both) => ({
		account: { subscription },
		payments,
		now: NOW
	});

	it('signed out: Get started / Start free', () => {
		expect(planAction(plan(), { account: null, payments: both }).kind).toBe('get-started');
		expect(planAction(plan({ priceMinor: 0 }), { account: null, payments: both }).kind).toBe(
			'start-free'
		);
	});
	it('no plan: buy, or start free', () => {
		expect(planAction(plan(), ctx(null))).toMatchObject({ kind: 'buy', disabled: false });
		expect(planAction(plan({ priceMinor: 0 }), ctx(null)).label).toBe('Start free');
	});
	it('the active plan with an end can be renewed', () => {
		const a = planAction(plan(), ctx(sub()));
		expect(a).toMatchObject({ kind: 'renew', label: 'Renew', warning: null });
		expect(a.note).toBe('Adds 30 days to your plan');
	});
	it('the active plan without an end, or free, is just current', () => {
		expect(planAction(plan(), ctx(sub({ expiresAt: null })))).toMatchObject({
			kind: 'current',
			disabled: true
		});
		const free = planAction(plan({ priceMinor: 0 }), ctx(sub()));
		expect(free).toMatchObject({ kind: 'current', disabled: true });
		expect(free.reason).toMatch(/again once it ends/);
	});
	it('another plan while one is active is a switch with a warning', () => {
		const a = planAction(plan({ id: 'p_max', name: 'Max' }), ctx(sub()));
		expect(a.kind).toBe('switch');
		expect(a.warning).toMatch(/Max replaces your Pro plan/);
		expect(a.warning).toMatch(/not carried over/);
		expect(planAction(plan({ id: 'p_free', priceMinor: 0 }), ctx(sub())).label).toBe(
			'Switch to free'
		);
	});
	it('the last plan after it ended is a renewal without warning', () => {
		const ended = sub({ expiresAt: NOW - DAY, active: false });
		expect(planAction(plan(), ctx(ended))).toMatchObject({ kind: 'renew', warning: null });
		expect(planAction(plan({ id: 'other' }), ctx(ended)).kind).toBe('buy');
	});
	it('re-checks expiry against the clock, not only the flag', () => {
		const stale = sub({ expiresAt: NOW - 1, active: true });
		expect(isSubscriptionActive(stale, NOW)).toBe(false);
		expect(planAction(plan({ id: 'other' }), ctx(stale)).kind).toBe('buy');
	});
	it('a deleted plan (planId null) never matches', () => {
		expect(planAction(plan(), ctx(sub({ planId: null }))).kind).toBe('switch');
	});
	it('paid plans are disabled with a reason when no payment method is on', () => {
		const none = { manual: false, stripe: false };
		const a = planAction(plan(), ctx(null, none));
		expect(a.disabled).toBe(true);
		expect(a.reason).toMatch(/redeem/);
		expect(planAction(plan({ priceMinor: 0 }), ctx(null, none)).disabled).toBe(false);
	});
});

const order = (over: Partial<Order> = {}): Order => ({
	id: 'o1',
	planId: 'p_pro',
	planName: 'Pro',
	amountMinor: 500,
	currency: 'USD',
	periodDays: 30,
	provider: 'stripe',
	status: 'pending',
	reference: null,
	note: null,
	createdAt: NOW,
	paidAt: null,
	...over
});

function fakeClock() {
	let t = 0;
	return {
		now: () => t,
		sleep: (ms: number) => {
			t += ms;
			return Promise.resolve();
		}
	};
}

describe('pollOrder', () => {
	it('resolves as soon as the order is paid', async () => {
		const clock = fakeClock();
		const answers = [order(), order(), order({ status: 'paid', paidAt: NOW })];
		let calls = 0;
		const out = await pollOrder({ fetchOrder: () => Promise.resolve(answers[calls++]), ...clock });
		expect(out.kind).toBe('paid');
		expect(calls).toBe(3);
		expect(clock.now()).toBe(4000);
	});
	it('reports a cancelled order', async () => {
		const out = await pollOrder({
			fetchOrder: () => Promise.resolve(order({ status: 'cancelled' })),
			...fakeClock()
		});
		expect(out.kind).toBe('cancelled');
	});
	it('gives up after the time limit with the last state', async () => {
		const clock = fakeClock();
		let calls = 0;
		const out = await pollOrder({
			fetchOrder: () => Promise.resolve((calls++, order())),
			timeoutMs: 60_000,
			intervalMs: 2000,
			...clock
		});
		expect(out).toMatchObject({ kind: 'timeout', order: { status: 'pending' } });
		// at 0 s and every 2 s up to and including 60 s
		expect(calls).toBe(31);
		expect(clock.now()).toBeLessThanOrEqual(60_000);
	});
	it('retries through failed requests and missing orders', async () => {
		let calls = 0;
		const out = await pollOrder({
			fetchOrder: () => {
				calls++;
				if (calls === 1) return Promise.reject(new Error('offline'));
				if (calls === 2) return Promise.resolve(null);
				return Promise.resolve(order({ status: 'paid' }));
			},
			...fakeClock()
		});
		expect(out.kind).toBe('paid');
	});
	it('stops when aborted', async () => {
		const ctrl = new AbortController();
		const clock = fakeClock();
		const out = await pollOrder({
			fetchOrder: () => {
				ctrl.abort();
				return Promise.resolve(order());
			},
			signal: ctrl.signal,
			...clock
		});
		expect(out.kind).toBe('aborted');
	});
});

describe('orders', () => {
	it('finds the pending order', () => {
		expect(pendingOrder([order({ status: 'paid' }), order({ id: 'o2' })])?.id).toBe('o2');
		expect(pendingOrder([order({ status: 'cancelled' })])).toBeNull();
	});
	it('reads the checkout return parameters and ignores odd values', () => {
		const u = (q: string) => new URL(`http://x/billing${q}`);
		expect(returnParam(u('?paid=o_123'))).toEqual({ paid: 'o_123', cancelled: null });
		expect(returnParam(u('?cancelled=o_9'))).toEqual({ paid: null, cancelled: 'o_9' });
		expect(returnParam(u('?paid=../../x'))).toEqual({ paid: null, cancelled: null });
	});
});
