import { describe, expect, it } from 'vitest';
import { ApiError } from '../api/client';
import type { Order, Plan, SiteSettings, Subscription, Voucher } from '../api/types';
import { onPublicAddress, setupChecklist } from './checklist';
import { checkWhole, fieldError } from './fields';
import { endOfDay, grantBody, grantError, planCell, toDateInput } from './grant';
import { applyOrder, ordersQuery, pendingBadge } from './orders';
import {
	formToPlan,
	gbToMb,
	mbToGb,
	newPlanForm,
	parsePrice,
	planErrorField,
	planFormErrors,
	planToForm,
	previewPlan,
	priceText
} from './plan-form';
import { groupErrors, groupPatch, siteGroups } from './site-form';
import {
	batchFileName,
	batchText,
	formatCode,
	newVoucherForm,
	voucherBody,
	voucherFormErrors,
	voucherPeriod,
	voucherStatus
} from './vouchers';

const DAY = 86_400_000;
const NOW = new Date(2027, 0, 10, 12).getTime();

const plan: Plan = {
	id: 'p1',
	name: 'Movie night',
	description: 'Every week.',
	perks: ['A sofa'],
	priceMinor: 450,
	currency: 'USD',
	periodDays: 30,
	storageMb: 1536,
	maxViewers: 6,
	maxRooms: 3,
	downloads: true,
	calls: true,
	publicLinks: false,
	visible: true,
	highlight: false,
	sort: 2,
	createdAt: 1
};

describe('plan form: price', () => {
	it.each([
		['4.50', 'USD', 450],
		['4,5', 'USD', 450],
		['4.35', 'USD', 435],
		['0', 'USD', 0],
		['500', 'JPY', 500],
		['500.00', 'JPY', 500],
		['1.250', 'KWD', 1250],
		['1.5', 'KWD', 1500]
	])('%s %s → %i', (text, currency, minor) => {
		expect(parsePrice(text, currency)).toBe(minor);
	});

	it.each([
		['4.505', 'USD'],
		['500.5', 'JPY'],
		['1.2505', 'KWD'],
		['', 'USD'],
		['-1', 'USD'],
		['1e3', 'USD'],
		['1,000.00', 'USD']
	])('refuses %s %s', (text, currency) => {
		expect(parsePrice(text, currency)).toBeNull();
	});

	it('shows a stored price as it would be typed', () => {
		expect(priceText(450, 'USD')).toBe('4.50');
		expect(priceText(500, 'USD')).toBe('5');
		expect(priceText(500, 'JPY')).toBe('500');
		expect(priceText(1250, 'KWD')).toBe('1.250');
		for (const c of ['USD', 'JPY', 'KWD']) {
			for (const n of [0, 1, 99, 100, 435, 12_345]) {
				expect(parsePrice(priceText(n, c), c)).toBe(n);
			}
		}
	});
});

describe('plan form: storage', () => {
	it('converts GB and MB both ways without loss', () => {
		expect(gbToMb('2')).toBe(2048);
		expect(gbToMb('1,5')).toBe(1536);
		expect(mbToGb(1536)).toBe('1.5');
		for (const mb of [1, 500, 1000, 1025, 9_999_999]) expect(gbToMb(mbToGb(mb))).toBe(mb);
	});
	it('refuses nothing, zero and words', () => {
		for (const t of ['', '0', '-2', 'two']) expect(gbToMb(t)).toBeNull();
	});
});

describe('plan form ↔ payload', () => {
	it('round-trips a plan', () => {
		const { id, createdAt } = plan;
		expect({ id, createdAt, ...formToPlan(planToForm(plan)) }).toEqual(plan);
		expect(planFormErrors(planToForm(plan))).toEqual({});
	});
	it('round-trips every kind of period', () => {
		for (const periodDays of [0, 7, 30, 90, 365]) {
			expect(formToPlan(planToForm({ ...plan, periodDays })).periodDays).toBe(periodDays);
		}
		expect(planToForm({ ...plan, periodDays: 7 })).toMatchObject({
			period: 'custom',
			customDays: '7'
		});
	});
	it('no storage means 0 MB and no downloads', () => {
		const out = formToPlan({ ...planToForm(plan), noStorage: true });
		expect(out).toMatchObject({ storageMb: 0, downloads: false });
		expect(planFormErrors({ ...planToForm(plan), noStorage: true, storageGb: '' })).toEqual({});
	});
	it('drops blank perk lines and trims the rest', () => {
		expect(formToPlan({ ...planToForm(plan), perks: [' a ', '', '  '] }).perks).toEqual(['a']);
	});
	it('names what is wrong', () => {
		const e = planFormErrors({
			...newPlanForm(),
			currency: 'JPY',
			price: '4.5',
			period: 'custom',
			customDays: '0',
			storageGb: '',
			maxViewers: '501',
			maxRooms: 'x',
			sort: '1.5'
		});
		expect(Object.keys(e).sort()).toEqual(
			['customDays', 'maxRooms', 'maxViewers', 'name', 'price', 'sort', 'storageGb'].sort()
		);
		expect(e.price).toContain('no decimals');
	});
	it('starts after the last plan, in its currency', () => {
		expect(newPlanForm([{ currency: 'EUR', sort: 4 }])).toMatchObject({
			currency: 'EUR',
			sort: '5'
		});
	});
	it('previews an unfinished form', () => {
		expect(previewPlan({ ...newPlanForm(), currency: 'U' })).toMatchObject({
			name: 'Plan name',
			priceMinor: 0,
			currency: 'USD'
		});
	});
	it('maps API fields to form fields', () => {
		expect(planErrorField('priceMinor')).toBe('price');
		expect(planErrorField('name')).toBe('name');
		expect(planErrorField('nope')).toBeNull();
	});
});

describe('voucher codes', () => {
	it('groups a code whatever came in', () => {
		expect(formatCode('k7qm2xwd9hpat4re')).toBe('K7QM-2XWD-9HPA-T4RE');
		expect(formatCode('K7QM-2XWD-9HPA-T4RE')).toBe('K7QM-2XWD-9HPA-T4RE');
		expect(formatCode('')).toBe('');
	});
	it('writes a batch one per line', () => {
		expect(batchText([{ code: 'AAAABBBBCCCCDDDD' }, { code: 'EEEE-FFFF-GGGG-HHHH' }])).toBe(
			'AAAA-BBBB-CCCC-DDDD\nEEEE-FFFF-GGGG-HHHH\n'
		);
		expect(batchText([])).toBe('');
	});
	it('names the file after plan and day', () => {
		expect(batchFileName('Movie night!', new Date(2027, 0, 5))).toBe(
			'codes-movie-night-2027-01-05.txt'
		);
		expect(batchFileName('فیلم', new Date(2027, 0, 5))).toBe('codes-2027-01-05.txt');
	});
	it('tells used, expired and active apart', () => {
		const v = (o: Partial<Voucher>) => ({ uses: 0, maxUses: 1, expiresAt: null, ...o });
		expect(voucherStatus(v({}), NOW)).toBe('active');
		expect(voucherStatus(v({ uses: 1 }), NOW)).toBe('used');
		expect(voucherStatus(v({ expiresAt: NOW }), NOW)).toBe('expired');
	});
	it('says the period', () => {
		expect(voucherPeriod(null)).toBe('the plan’s period');
		expect(voucherPeriod(0)).toBe('never ends');
		expect(voucherPeriod(7)).toBe('7 days');
	});
	it('sends only what was chosen', () => {
		expect(voucherBody(newVoucherForm('p1'))).toEqual({ planId: 'p1', count: 1, maxUses: 1 });
		expect(
			voucherBody({
				planId: 'p1',
				count: '20',
				maxUses: '2',
				period: 'never',
				customDays: '',
				expiresInDays: '30',
				note: ' Shop '
			})
		).toEqual({
			planId: 'p1',
			count: 20,
			maxUses: 2,
			periodDays: 0,
			expiresInDays: 30,
			note: 'Shop'
		});
	});
	it('checks the numbers', () => {
		const f = { ...newVoucherForm(), count: '501', maxUses: '0', expiresInDays: 'x' };
		expect(Object.keys(voucherFormErrors(f)).sort()).toEqual(
			['count', 'expiresInDays', 'maxUses', 'planId'].sort()
		);
		expect(voucherFormErrors(newVoucherForm('p1'))).toEqual({});
	});
});

const SETTINGS: SiteSettings = {
	siteName: 'Sameframe',
	tagline: '',
	heroTitle: '',
	heroText: '',
	contact: '',
	signupOpen: true,
	manualPayments: true,
	paymentInstructions: '',
	showGithub: true,
	guestLinks: false,
	demo: { enabled: false, media: null, seats: 2 },
	terms: '',
	privacy: ''
};

describe('setup checklist', () => {
	const run = (
		s: Partial<SiteSettings> = {},
		site = { plans: [] as Plan[], payments: { manual: true, stripe: false } },
		location = { protocol: 'http:', hostname: 'localhost' }
	) =>
		setupChecklist({ site, settings: { ...SETTINGS, ...s }, location })
			.filter((i) => i.done)
			.map((i) => i.key);

	it('starts with nothing done', () => expect(run()).toEqual([]));
	it('ticks each line for its own reason', () => {
		expect(run({}, undefined, { protocol: 'https:', hostname: 'watch.example' })).toEqual([
			'address'
		]);
		expect(run({}, { plans: [plan], payments: { manual: true, stripe: false } })).toEqual([
			'plans'
		]);
		expect(run({ paymentInstructions: 'IBAN' })).toEqual(['payments']);
		expect(run({ paymentInstructions: 'IBAN', manualPayments: false })).toEqual([]);
		expect(run({}, { plans: [], payments: { manual: false, stripe: true } })).toEqual(['payments']);
		const media = { kind: 'url' as const, url: 'https://x/y.mp4' };
		expect(run({ demo: { enabled: true, media, seats: 2 } })).toEqual(['demo']);
		expect(run({ demo: { enabled: false, media, seats: 2 } })).toEqual([]);
		expect(run({ terms: 'x' })).toEqual([]);
		expect(run({ terms: 'x', privacy: 'y' })).toEqual(['legal']);
	});
	it('only an https address that is not this machine counts as public', () => {
		expect(onPublicAddress({ protocol: 'https:', hostname: 'localhost' })).toBe(false);
		expect(onPublicAddress({ protocol: 'https:', hostname: '127.0.0.1' })).toBe(false);
		expect(onPublicAddress({ protocol: 'https:', hostname: '[::1]' })).toBe(false);
		expect(onPublicAddress({ protocol: 'http:', hostname: 'watch.example' })).toBe(false);
	});
});

describe('orders', () => {
	const order = (id: string, status: Order['status']): Order => ({
		id,
		planId: 'p1',
		planName: 'Movie night',
		amountMinor: 500,
		currency: 'USD',
		periodDays: 30,
		provider: 'manual',
		status,
		reference: null,
		note: null,
		createdAt: 1,
		paidAt: null
	});

	it('sends only the filters in use', () => {
		expect(ordersQuery('all', '  ')).toEqual({});
		expect(ordersQuery('pending', ' ava ')).toEqual({ status: 'pending', q: 'ava' });
	});
	it('updates a row, or drops it from a list it left', () => {
		const list = [order('a', 'pending'), order('b', 'pending')];
		const paid = order('a', 'paid');
		expect(applyOrder(list, paid, 'pending').map((o) => o.id)).toEqual(['b']);
		expect(applyOrder(list, paid, 'all').map((o) => o.status)).toEqual(['paid', 'pending']);
	});
	it('counts pending orders on the tab', () => {
		expect(pendingBadge(null)).toBeNull();
		expect(pendingBadge(0)).toBeNull();
		expect(pendingBadge(3)).toBe('3');
		expect(pendingBadge(200)).toBe('200+');
	});
});

describe('set plan', () => {
	it('leaves the end out for the plan’s period, null for never', () => {
		expect(grantBody({ planId: 'p1', end: 'period', date: '' })).toEqual({ planId: 'p1' });
		expect(grantBody({ planId: 'p1', end: 'never', date: '' })).toEqual({
			planId: 'p1',
			expiresAt: null
		});
		expect(grantBody({ planId: 'p1', end: 'date', date: '2027-02-01' })).toEqual({
			planId: 'p1',
			expiresAt: new Date(2027, 1, 1, 23, 59, 59, 999).getTime()
		});
		expect(grantBody({ planId: '', end: 'date', date: '' })).toEqual({ planId: null });
	});
	it('needs a real day that is not over', () => {
		const f = (date: string) => grantError({ planId: 'p1', end: 'date', date }, NOW);
		expect(f('')).not.toBeNull();
		expect(f('2027-01-09')).not.toBeNull();
		expect(f('2027-01-10')).toBeNull();
		expect(endOfDay('2027-02-30')).toBeNull();
		expect(toDateInput(endOfDay('2027-02-28')!)).toBe('2027-02-28');
	});
	it('describes a user’s plan', () => {
		const sub = (o: Partial<Subscription>) =>
			({ planId: 'p1', planName: 'Club', active: true, startedAt: 0, ...o }) as Subscription;
		expect(planCell(null, NOW)).toBeNull();
		expect(planCell(sub({ expiresAt: null }), NOW)).toEqual({
			name: 'Club',
			detail: 'never ends',
			active: true
		});
		expect(planCell(sub({ expiresAt: NOW + 5 * DAY }), NOW)?.detail).toBe('ends in 5 days');
		expect(planCell(sub({ expiresAt: NOW - DAY }), NOW)).toMatchObject({ active: false });
	});
});

describe('site settings', () => {
	it('private mode has the name and the public links only', () => {
		expect(siteGroups('private')).toEqual(['identity', 'guests']);
		const draft = { ...SETTINGS, siteName: 'Home', tagline: 'x' };
		expect(groupPatch('identity', 'private', draft, SETTINGS)).toEqual({ siteName: 'Home' });
	});
	it('saves only what changed in the group', () => {
		const draft = { ...SETTINGS, tagline: 'Hi', terms: 'T' };
		expect(groupPatch('identity', 'hosted', draft, SETTINGS)).toEqual({ tagline: 'Hi' });
		expect(groupPatch('legal', 'hosted', draft, SETTINGS)).toEqual({ terms: 'T' });
		expect(groupPatch('demo', 'hosted', draft, SETTINGS)).toBeNull();
	});
	it('a demo needs something to play', () => {
		const demo = (media: SiteSettings['demo']['media'], enabled = true) =>
			groupErrors('demo', { ...SETTINGS, demo: { enabled, media, seats: 2 } });
		expect(demo(null)).toHaveProperty(['demo.media']);
		expect(demo(null, false)).toEqual({});
		expect(demo({ kind: 'url', url: 'film.mp4' })).toHaveProperty(['demo.media.url']);
		expect(demo({ kind: 'url', url: 'https://x/film.mp4' })).toEqual({});
	});
});

describe('server field errors', () => {
	const bad = (message: string, field?: string) =>
		new ApiError(400, 'bad_request', message, undefined, field);
	it('takes the field from the message prefix', () => {
		expect(fieldError(bad('siteName: 1–40 characters on one line.'))).toEqual({
			field: 'siteName',
			message: '1–40 characters on one line.'
		});
		expect(fieldError(bad('demo.media.url: use https.'))).toEqual({
			field: 'demo.media.url',
			message: 'Use https.'
		});
	});
	it('prefers error.field and leaves ordinary messages alone', () => {
		expect(fieldError(bad('This address is taken.', 'email'))).toEqual({
			field: 'email',
			message: 'This address is taken.'
		});
		expect(fieldError(bad('Sorry: no.'))).toEqual({ field: null, message: 'Sorry: no.' });
	});
	it('checks whole numbers', () => {
		expect(checkWhole('5', 1, 10)).toBeNull();
		for (const t of ['', '0', '11', '1.5', '-1']) expect(checkWhole(t, 1, 10)).not.toBeNull();
	});
});
