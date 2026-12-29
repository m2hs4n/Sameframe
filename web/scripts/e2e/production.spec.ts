/**
 * The product flows of production mode (docs/PRODUCTION.md) with real browsers against the real
 * server: the operator sets up the shop, visitors sign up, try the demo, buy, redeem, fill their
 * storage and their seats, invite guests, run out of plan and leave. Everything under test is
 * clicked and typed; the API is used for set-up only.
 *
 * Needs a server in production mode with an EMPTY data directory that serves the built SPA (so
 * the real CSP applies), and the media server of room-sync.spec.ts:
 *
 *   SAMEFRAME_MODE=production SAMEFRAME_TRUST_PROXY=true SAMEFRAME_STATIC_DIR=../web/build \
 *   SAMEFRAME_PUBLIC_URL=http://127.0.0.1:8080 SAMEFRAME_DATA_DIR=$(mktemp -d) …
 *   E2E_BASE_URL=http://127.0.0.1:8080 E2E_MEDIA_DIR=/path/to/media npm run test:e2e -- production
 *
 * `SAMEFRAME_TRUST_PROXY=true` is how the suite lives with the limits per IP address (5 sign-ups
 * an hour, 10 guest joins in 10 minutes): every person here has an address of their own, sent as
 * a reverse proxy would (`X-Forwarded-For`). The limits themselves stay on.
 */
import path from 'node:path';
import {
	expect,
	test,
	type Browser,
	type BrowserContext,
	type Locator,
	type Page
} from '@playwright/test';
import { api, blur, env, login, newE2EContext, onlyInMode, probe, probeBoth } from './helpers';
import { newProblems, watch, type Expected } from './watch';

test.describe.configure({ mode: 'serial' });
onlyInMode('production');
test.skip(!env.mediaDir, 'E2E_MEDIA_DIR not set');

const DESKTOP = { width: 1280, height: 800 };
const PHONE = { width: 390, height: 844 };
const PASSWORD = 'e2e-password-1';
const GITHUB = 'https://github.com/m2hs4n/Sameframe';
const INSTRUCTIONS = 'Send the amount to the test account.\nWrite the order number in the note.';

/* ---- people: one browser context each, opened when a test needs them ----------------------- */

type Person = 'admin' | 'mira' | 'theo' | 'nora' | 'gus' | 'visitor';
const IP: Record<Person, string> = {
	admin: '198.51.100.1',
	mira: '198.51.100.2',
	theo: '198.51.100.3',
	nora: '198.51.100.4',
	gus: '198.51.100.5',
	visitor: '198.51.100.6'
};
type State = Awaited<ReturnType<BrowserContext['storageState']>>;
const saved = new Map<Person, State>();
const open = new Map<Person, BrowserContext>();

const ALWAYS: Expected[] = [[/^\/api\/auth\/me$/, 401]];
const problems = newProblems([...ALWAYS]);
/** A refusal of our API that the current test provokes. */
const expectRefusal = (re: RegExp, status: number) => problems.expected.push([re, status]);

/** A page of `who`, signed in as they were when their last page was closed. */
async function as(browser: Browser, who: Person, viewport = DESKTOP): Promise<Page> {
	const ctx = await newE2EContext(browser, viewport, {
		storageState: saved.get(who),
		extraHTTPHeaders: { 'X-Forwarded-For': IP[who] },
		reducedMotion: 'reduce'
	});
	await watch(ctx, problems);
	open.set(who, ctx);
	return ctx.newPage();
}

/** Closes `who`'s browser; their session is kept for the next `as`. */
async function leave(who: Person) {
	const ctx = open.get(who);
	if (!ctx) return;
	open.delete(who);
	saved.set(who, await ctx.storageState());
	await ctx.close();
}

test.beforeAll(async ({ browser }) => {
	const res = await fetch(new URL('/api/site', env.base));
	const { plans } = (await res.json()) as { plans: unknown[] };
	expect(plans, 'this spec needs a server with an empty data directory').toEqual([]);
	const ctx = await newE2EContext(browser, DESKTOP);
	await login(ctx.request, env.adminUser, env.adminPass);
	saved.set('admin', await ctx.storageState());
	await ctx.close();
});

test.beforeEach(() => {
	problems.step = test.info().title.split(' ')[0];
	problems.expected = [...ALWAYS];
});

test.afterEach(async () => {
	for (const who of [...open.keys()]) await leave(who);
	const { csp, other } = problems;
	problems.csp = [];
	problems.other = [];
	expect(csp, 'CSP violations').toEqual([]);
	expect(other, 'unexpected errors').toEqual([]);
});

/* ---- helpers ------------------------------------------------------------------------------- */

const nav = (p: Page, name: string) =>
	p.getByRole('navigation').getByRole('link', { name, exact: true }).first();
const toast = (p: Page, text: string | RegExp) =>
	p.getByRole('region', { name: 'Notifications' }).getByText(text);
const card = (p: Page, plan: string) =>
	p.getByRole('article').filter({ has: p.getByRole('heading', { name: plan, exact: true }) });
const adminTab = (p: Page, name: string) => p.getByRole('tab', { name: new RegExp(`^${name}`) });
const group = (p: Page, name: string) => p.getByRole('group', { name, exact: true });
const inviteButton = (p: Page) =>
	p.getByTestId('room-topbar').getByRole('button', { name: 'Invite', exact: true });
const row = (p: Page, name: string) =>
	p.locator('[data-testid="member-row"]').and(p.locator(`[data-user="${name}"]`));

async function setSwitch(sw: Locator, on: boolean) {
	if ((await sw.getAttribute('aria-checked')) !== String(on)) await sw.click();
	await expect(sw).toHaveAttribute('aria-checked', String(on));
}

/** The control is there, cannot be used, and says why when pointed at. */
async function explains(p: Page, button: Locator, reason: string | RegExp) {
	await expect(button).toHaveAttribute('aria-disabled', 'true');
	await button.hover();
	await expect(
		p.locator('[data-tooltip-content]').filter({ hasText: reason }).first()
	).toBeVisible();
	await p.mouse.move(0, 0);
}

async function noSidewaysScroll(p: Page, what: string) {
	const w = await p.evaluate(() => {
		const d = document.documentElement;
		return { scroll: d.scrollWidth, client: d.clientWidth };
	});
	expect(w.scroll, `${what} is wider than the phone`).toBeLessThanOrEqual(w.client);
}

async function signUp(p: Page, username: string, email: string, password = PASSWORD) {
	await p.getByLabel('Username').fill(username);
	await p.getByLabel('E-mail').fill(email);
	await p.getByLabel('Password', { exact: true }).fill(password);
	await p.getByRole('button', { name: 'Create account' }).click();
}

async function openRoom(p: Page, url: string) {
	await p.goto(url);
	await expect(p.getByTestId('room')).toBeVisible({ timeout: 20_000 });
}

async function newRoom(p: Page, name: string): Promise<string> {
	await p.goto('/');
	await p.getByRole('button', { name: 'New room' }).first().click();
	const dialog = p.getByRole('dialog');
	await dialog.getByLabel('Name').fill(name);
	await dialog.getByRole('button', { name: 'Create room' }).click();
	await p.waitForURL(/\/room\//);
	await expect(p.getByTestId('room')).toBeVisible({ timeout: 20_000 });
	return new URL(p.url()).pathname;
}

/** Both play the same thing at the same place. */
async function inSync(a: Page, b: Page) {
	await expect
		.poll(
			async () => {
				const s = await probeBoth(a, b);
				const same = s.a.mediaId !== null && s.a.mediaId === s.b.mediaId;
				return same && !s.a.paused && !s.b.paused && s.a.t > 0.5 && s.diff < 0.3;
			},
			{ timeout: 20_000, intervals: [250] }
		)
		.toBe(true);
}

const gone = (p: Page, reason: string) =>
	expect(p.getByTestId('room-gone')).toHaveAttribute('data-reason', reason, { timeout: 15_000 });

type Order = { id: string; status: string };
/** The operator confirms the newest pending order (set-up; test 6 does it by hand). */
async function confirmPending(browser: Browser) {
	const admin = await as(browser, 'admin');
	const { orders } = await api.get<{ orders: Order[] }>(
		admin.context().request,
		'/api/admin/orders?status=pending'
	);
	expect(orders).toHaveLength(1);
	await api.post(admin.context().request, `/api/admin/orders/${orders[0].id}/paid`);
	await leave('admin');
}

/* ---- shared between the tests -------------------------------------------------------------- */

let demoRoom = '';
let theoRoom = '';
let noraRoom = '';
let guestLink = '';
let codes: string[] = [];
let fileId = '';

/* ---- the shop ------------------------------------------------------------------------------ */

test('1. the operator sets up the shop and the checklist follows', async ({ browser }) => {
	const p = await as(browser, 'admin');
	await p.goto('/admin');
	const check = (label: string) => p.locator('li[data-done]').filter({ hasText: label });
	const back = async () => {
		await adminTab(p, 'Overview').click();
		await expect(p.getByText(/^\d of 5 done$/)).toBeVisible();
	};
	const steps = ['At least one visible plan', 'A way to pay', 'A demo film', 'Terms and privacy'];
	for (const s of steps) await expect(check(s)).toHaveAttribute('data-done', 'false');

	// Plans.
	await p.getByRole('button', { name: 'Set up: At least one visible plan' }).click();
	const dialog = p.getByRole('dialog');
	type NewPlan = {
		name: string;
		price: string;
		period: string;
		storage: string | null;
		people: string;
		rooms: string;
		calls?: boolean;
		links?: boolean;
		popular?: boolean;
	};
	const addPlan = async (f: NewPlan) => {
		await p.getByRole('button', { name: 'New plan' }).first().click();
		await dialog.getByLabel('Name', { exact: true }).fill(f.name);
		await dialog.getByLabel('Price', { exact: true }).fill(f.price);
		await dialog.getByLabel('Period', { exact: true }).selectOption({ label: f.period });
		if (f.storage) await dialog.getByLabel('Storage (GB)').fill(f.storage);
		else await dialog.getByText('No storage (streaming only)').click();
		await dialog.getByLabel('People in a room').fill(f.people);
		await dialog.getByLabel('Rooms', { exact: true }).fill(f.rooms);
		await setSwitch(dialog.getByRole('switch', { name: 'Calls' }), !!f.calls);
		await setSwitch(dialog.getByRole('switch', { name: 'Public links' }), !!f.links);
		await setSwitch(dialog.getByRole('switch', { name: 'Most popular' }), !!f.popular);
		await dialog.getByRole('button', { name: 'Create plan' }).click();
		await expect(dialog).toHaveCount(0);
		await expect(
			p.getByRole('table').getByRole('button', { name: f.name, exact: true })
		).toBeVisible();
	};
	await addPlan({
		name: 'Watch',
		price: '0',
		period: 'Never expires',
		storage: null,
		people: '2',
		rooms: '1'
	});
	// 0.02 GB = 20 MB: long.mp4 fits once.
	await addPlan({
		name: 'Movie night',
		price: '5',
		period: '30 days',
		storage: '0.02',
		people: '2',
		rooms: '3',
		calls: true,
		links: true,
		popular: true
	});
	await addPlan({
		name: 'Film club',
		price: '99',
		period: '365 days',
		storage: null,
		people: '20',
		rooms: '10'
	});
	await back();
	await expect(check(steps[0])).toHaveAttribute('data-done', 'true');
	await expect(check(steps[1])).toHaveAttribute('data-done', 'false');

	// Payment instructions.
	await p.getByRole('button', { name: `Set up: ${steps[1]}` }).click();
	await group(p, 'Payments').getByLabel('Payment instructions').fill(INSTRUCTIONS);
	await expect(group(p, 'Payments').getByText('Card payments with Stripe are off.')).toBeVisible();
	await p.getByRole('button', { name: 'Save Payments' }).click();
	await expect(toast(p, 'Saved')).toBeVisible();
	await back();
	await expect(check(steps[1])).toHaveAttribute('data-done', 'true');

	// The demo: a link to a film.
	await p.getByRole('button', { name: `Set up: ${steps[2]}` }).click();
	const demo = group(p, 'Demo');
	await setSwitch(demo.getByRole('switch', { name: 'Offer the demo' }), true);
	await demo.getByLabel('Link', { exact: true }).fill(`${env.media}/long.mp4`);
	await p.getByRole('button', { name: 'Save Demo' }).click();
	await expect(p.getByRole('button', { name: 'Save Demo' })).toBeDisabled();
	await back();
	await expect(check(steps[2])).toHaveAttribute('data-done', 'true');

	// Terms and privacy.
	await p.getByRole('button', { name: `Set up: ${steps[3]}` }).click();
	await group(p, 'Legal').getByLabel('Terms').fill('Be kind.\n<b>No</b> refunds.');
	await group(p, 'Legal').getByLabel('Privacy').fill('We keep your address and nothing else.');
	await p.getByRole('button', { name: 'Save Legal' }).click();
	await expect(p.getByRole('button', { name: 'Save Legal' })).toBeDisabled();
	await group(p, 'Identity').getByLabel('Contact').fill('help@example.com');
	await p.getByRole('button', { name: 'Save Identity' }).click();
	await expect(p.getByRole('button', { name: 'Save Identity' })).toBeDisabled();
	await back();
	await expect(check(steps[3])).toHaveAttribute('data-done', 'true');
});

test('2. a visitor sees the landing page with those plans', async ({ browser }) => {
	const p = await as(browser, 'visitor');
	await p.goto('/');
	await expect(p.getByRole('heading', { level: 1 })).toHaveText(
		'Watch together. Same frame, every screen.'
	);
	const pricing = p.locator('#pricing');
	await expect(pricing.getByRole('article')).toHaveCount(3);
	await expect(card(p, 'Watch')).toContainText('Free');
	await expect(card(p, 'Watch').getByRole('link', { name: 'Start free' })).toBeVisible();
	await expect(card(p, 'Movie night')).toContainText('$5');
	await expect(card(p, 'Movie night')).toContainText('30 days');
	await expect(card(p, 'Movie night')).toContainText('Most popular');
	await expect(card(p, 'Movie night')).toContainText('Up to 2 people in a room');
	await expect(card(p, 'Film club')).toContainText('$99');
	await expect(card(p, 'Film club')).toContainText('Streaming only');
	const github = p.getByRole('link', { name: 'View on GitHub' });
	await expect(github).toHaveAttribute('href', GITHUB);
	await expect(github).toHaveAttribute('target', '_blank');
	await expect(p.getByText('help@example.com').last()).toBeVisible();

	// Legal pages: plain text, never markup.
	await p.getByRole('link', { name: 'Terms' }).click();
	await expect(p).toHaveURL(/\/terms$/);
	await expect(p.getByText('<b>No</b> refunds.')).toBeVisible();
	await p.goto('/');
	await p.getByRole('link', { name: 'Privacy' }).click();
	await expect(p.getByText('We keep your address and nothing else.')).toBeVisible();

	// The app is closed to visitors.
	await p.goto('/library');
	await expect(p).toHaveURL(/\/login\?next=/);
});

/* ---- accounts and the demo ----------------------------------------------------------------- */

test('3. signing up: errors at their field, then Plans, and nothing else works yet', async ({
	browser
}) => {
	const setup = await as(browser, 'theo');
	await api.post(setup.context().request, '/api/auth/signup', {
		username: 'theo',
		email: 'theo@example.com',
		password: PASSWORD
	});
	await leave('theo');

	const p = await as(browser, 'mira');
	expectRefusal(/^\/api\/auth\/signup$/, 409);
	await p.goto('/');
	await p.getByRole('banner').getByRole('link', { name: 'Get started' }).click();
	const field = (name: string) => p.getByLabel(name, { exact: true });

	await signUp(p, 'm', 'mira', 'short');
	await expect(field('Username')).toHaveAttribute('aria-invalid', 'true');
	await expect(field('E-mail')).toHaveAccessibleDescription(/e-mail address/);
	await expect(field('Password')).toHaveAccessibleDescription(/8 characters/);

	await signUp(p, 'Theo', 'mira@example.com');
	await expect(field('Username')).toHaveAccessibleDescription('That username is taken.');
	await expect(field('E-mail')).not.toHaveAttribute('aria-invalid', 'true');

	await signUp(p, 'mira', 'THEO@example.com');
	await expect(field('E-mail')).toHaveAccessibleDescription(/already registered/);
	await expect(field('Username')).not.toHaveAttribute('aria-invalid', 'true');

	await signUp(p, 'mira', 'mira@example.com');
	await expect(p).toHaveURL(/\/billing$/);
	await expect(p.getByRole('heading', { name: 'You are on no plan' })).toBeVisible();

	await nav(p, 'Rooms').click();
	await expect(p.getByRole('heading', { name: 'You are on no plan' })).toBeVisible();
	await explains(p, p.getByRole('button', { name: 'New room' }), 'Creating rooms needs a plan.');

	await nav(p, 'Library').click();
	await expect(p.getByTestId('storage-notice')).toContainText(
		'Adding files needs a plan with storage.'
	);
	await explains(
		p,
		p.getByRole('button', { name: 'Upload', exact: true }),
		'Adding files needs a plan with storage.'
	);
	await p.getByTestId('storage-notice').getByRole('link', { name: 'See plans' }).click();
	await expect(p).toHaveURL(/\/billing$/);
	await expect(nav(p, 'Downloads')).toHaveCount(0);
});

test('4. the demo: from the landing page into a room that plays, two in sync, a third is told it is full', async ({
	browser
}) => {
	const n = await as(browser, 'nora');
	await n.goto('/');
	await n.getByRole('link', { name: 'Try the demo' }).click();
	await expect(n).toHaveURL(/\/signup\?demo=1$/);
	await signUp(n, 'nora', 'nora@example.com');
	await n.waitForURL(/\/room\//);
	await expect(n.getByTestId('room')).toBeVisible({ timeout: 20_000 });
	await expect(n.getByTestId('demo-banner')).toContainText('up to 2 people');
	await leave('nora');

	const m = await as(browser, 'mira');
	await m.goto('/');
	await m.getByRole('button', { name: 'Try the demo' }).click();
	await m.waitForURL(/\/room\//);
	demoRoom = new URL(m.url()).pathname;
	await expect(m.getByTestId('room')).toBeVisible({ timeout: 20_000 });
	expect((await probe(m)).playing, 'the film waits at the start').toBe(false);

	// One film: nothing can be added.
	await expect(m.getByTestId('add-media')).toHaveCount(0);
	await m.getByRole('tab', { name: /^Queue/ }).click();
	await expect(m.getByTestId('queue-panel')).toBeVisible();
	await expect(m.getByTestId('add-media')).toHaveCount(0);

	const t = await as(browser, 'theo');
	await openRoom(t, demoRoom);
	await m.getByTestId('centre-play').click();
	await inSync(m, t);
	expect((await probe(m)).src).toContain('/long.mp4');
	await expect(m.getByRole('tab', { name: 'People 2 / 2' })).toBeVisible();
	await blur(t);
	await t.keyboard.press('k');
	await expect.poll(async () => (await probe(m)).paused).toBe(true);

	const x = await as(browser, 'nora');
	await x.goto(demoRoom);
	await gone(x, 'full');
	await expect(x.getByText('This room is full (2 of 2).')).toBeVisible();
	await expect(x.getByRole('link', { name: 'Back to rooms' })).toBeVisible();
});

/* ---- buying -------------------------------------------------------------------------------- */

test('5. a free plan: one room, and the limit is explained', async ({ browser }) => {
	const p = await as(browser, 'mira');
	await p.goto('/billing');
	await card(p, 'Watch').getByRole('button', { name: 'Start free' }).click();
	await expect(toast(p, 'You’re on Watch.')).toBeVisible();
	await expect(card(p, 'Watch').getByRole('button', { name: 'Current plan' })).toBeDisabled();
	await expect(p.getByText('Never ends')).toBeVisible();

	await nav(p, 'Rooms').click();
	await expect(p.getByText('0 of 1 room')).toBeVisible();
	await p.getByRole('button', { name: 'New room' }).first().click();
	// Rooms are never listed here (PRODUCTION §5.3), and this plan has no calls.
	const dialog = p.getByRole('dialog');
	await expect(dialog.getByRole('switch', { name: 'Chat' })).toBeVisible();
	await expect(dialog.getByRole('switch', { name: /dashboard/ })).toHaveCount(0);
	await expect(dialog.getByRole('switch', { name: /mic and camera/ })).toHaveCount(0);
	await dialog.getByLabel('Name').fill('Only room');
	await dialog.getByRole('button', { name: 'Create room' }).click();
	await p.waitForURL(/\/room\//);
	await expect(p.getByTestId('room')).toBeVisible({ timeout: 20_000 });
	await expect(p.getByRole('tab', { name: 'People 1 / 2' })).toBeVisible();

	await p.getByRole('link', { name: 'Back to rooms' }).click();
	await expect(p.getByText('1 of 1 room')).toBeVisible();
	await explains(
		p,
		p.getByRole('button', { name: 'New room' }).first(),
		/Your plan allows 1 room\. Delete one, or choose a bigger plan\./
	);
	await nav(p, 'Library').click();
	await expect(p.getByText('Your plan is streaming only')).toBeVisible();
});

test('6. a manual order: instructions, reference, the operator marks it paid', async ({
	browser
}) => {
	const t = await as(browser, 'theo');
	await t.goto('/billing');
	await card(t, 'Movie night').getByRole('button', { name: 'Choose plan' }).click();
	const pending = t.getByRole('region', { name: 'Movie night' });
	await expect(pending).toContainText('Waiting for your payment');
	await expect(pending).toContainText('$5');
	await expect(pending).toContainText('Send the amount to the test account.');
	// No Stripe on this server: nothing offers a card.
	await expect(t.getByRole('button', { name: /card/i })).toHaveCount(0);
	await pending.getByLabel('Payment reference').fill('TX-4711');
	await pending.getByRole('button', { name: 'I have paid' }).click();
	await expect(pending.getByText('Reference sent')).toBeVisible();

	const a = await as(browser, 'admin');
	await a.goto('/admin?tab=users');
	await expect(adminTab(a, 'Orders')).toHaveText(/Orders\s*1/);
	await adminTab(a, 'Orders').click();
	const order = a.getByRole('row').filter({ hasText: 'theo@example.com' });
	await expect(order).toContainText('TX-4711');
	await expect(order).toContainText('Pending');
	await order.getByRole('button', { name: 'Mark the order of theo paid' }).click();
	await a.getByRole('dialog').getByRole('button', { name: 'Mark paid' }).click();
	await expect(toast(a, 'theo is on Movie night now')).toBeVisible();
	await expect(order).toContainText('Paid');
	await expect(adminTab(a, 'Orders')).toHaveText(/^\s*Orders\s*$/);

	await t.reload();
	await expect(t.getByRole('heading', { name: 'Movie night' }).first()).toBeVisible();
	await expect(t.getByText('Waiting for your payment')).toHaveCount(0);
	await expect(t.getByRole('progressbar', { name: 'Storage: 0 B of 20 MB' })).toBeVisible();
	await expect(card(t, 'Movie night').getByRole('button', { name: 'Renew' })).toBeVisible();
});

test('7. codes: the operator generates them, one is redeemed, a wrong one is refused calmly', async ({
	browser
}) => {
	const a = await as(browser, 'admin');
	await a.goto('/admin?tab=codes');
	await a.getByRole('button', { name: 'Generate codes' }).click();
	const dialog = a.getByRole('dialog');
	await dialog.getByLabel('Plan', { exact: true }).selectOption({ label: 'Film club' });
	await dialog.getByLabel('How many codes').fill('2');
	await dialog.getByRole('button', { name: 'Generate' }).click();
	const batch = a.getByTestId('code-batch').getByRole('listitem');
	await expect(batch).toHaveCount(2);
	codes = (await batch.allTextContents()).map((c) => c.trim());
	expect(codes[0]).toMatch(/^[A-Z2-9]{4}(-[A-Z2-9]{4}){3}$/);
	await leave('admin');

	const n = await as(browser, 'nora');
	expectRefusal(/^\/api\/billing\/redeem$/, 404);
	await n.goto('/billing');
	const code = n.getByLabel('Code', { exact: true });
	await code.fill('AAAA-BBBB-CCCC-DDDD');
	await n.getByRole('button', { name: 'Redeem' }).click();
	await expect(code).toHaveAttribute('aria-invalid', 'true');
	await expect(code).toHaveAccessibleDescription(/code/i);
	await expect(n.getByRole('heading', { name: 'You are on no plan' })).toBeVisible();

	await code.fill(codes[0].toLowerCase());
	await n.getByRole('button', { name: 'Redeem' }).click();
	await expect(toast(n, 'Code redeemed: Film club')).toBeVisible();
	await expect(card(n, 'Film club').getByText('Current plan')).toBeVisible();
	// The new rights are there at once, without a reload.
	await nav(n, 'Rooms').click();
	await expect(n.getByText('0 of 10 rooms')).toBeVisible();
	await leave('nora');

	const again = await as(browser, 'admin');
	await again.goto('/admin?tab=codes');
	await expect(again.getByRole('listitem').filter({ hasText: codes[0] })).toContainText(
		/1 \/ 1\s*used/
	);
});

/* ---- what a plan contains ------------------------------------------------------------------ */

test('8. storage: a film that fits plays, one that does not is refused, and files stay private', async ({
	browser
}) => {
	const t = await as(browser, 'theo');
	await t.goto('/library');
	const bar = t.getByRole('main').getByRole('progressbar', { name: /^Storage:/ });
	await expect(bar).toHaveAccessibleName('Storage: 0 B of 20 MB');
	const upload = (files: Parameters<Locator['setInputFiles']>[0]) =>
		t.locator('input[type=file][multiple]').setInputFiles(files);
	const tray = t.getByRole('region', { name: 'Uploads' });
	await upload([path.join(env.mediaDir, 'long.mp4')]);
	await expect(tray.getByText('1 upload complete')).toBeVisible({ timeout: 60_000 });
	await expect(bar).toHaveAccessibleName(/^Storage: [1-9]\d?(\.\d+)? MB of 20 MB$/);

	expectRefusal(/^\/api\/uploads$/, 413);
	await upload([{ name: 'too-big.mp4', mimeType: 'video/mp4', buffer: Buffer.alloc(12_000_000) }]);
	const notice = tray.getByTestId('plan-notice');
	await expect(notice).toBeVisible();
	await expect(notice.getByRole('link', { name: 'See plans' })).toBeVisible();
	await expect(bar).toHaveAccessibleName(/^Storage: [1-9]\d?(\.\d+)? MB of 20 MB$/);
	await tray.getByRole('button', { name: 'Close uploads' }).click();

	theoRoom = await newRoom(t, 'Theo’s cinema');
	await t.locator('.a-info').getByRole('button', { name: 'Library' }).click();
	const film = t.getByTestId('library-picker').getByRole('button', { name: /long\.mp4/ });
	await expect(film).toBeEnabled({ timeout: 60_000 });
	await film.click();
	await t.getByRole('dialog').getByRole('button', { name: 'Play now' }).click();
	await expect.poll(async () => (await probe(t)).src).toContain('/api/files/');
	fileId = (await probe(t)).src.split('/api/files/')[1].split('/')[0];

	// Another customer: not in the library, not by address …
	const n = await as(browser, 'nora');
	await n.goto('/library');
	await expect(n.getByText('This folder is empty.')).toBeVisible();
	await n.getByLabel('Search the library').fill('long');
	await expect(n.getByText('No files match “long”.')).toBeVisible();
	const stream = `/api/files/${fileId}/stream`;
	const head = { headers: { Range: 'bytes=0-99' } };
	expect((await n.request.get(stream, head)).status()).toBe(404);
	// … but as a member of the owner's room.
	await openRoom(n, theoRoom);
	await inSync(t, n);
	expect((await n.request.get(stream, head)).status()).toBe(206);
	expect((await n.request.get(`/api/files/${fileId}/download`)).status()).toBe(404);
	await n.goto('/');
	await expect
		.poll(async () => (await n.request.get(stream, head)).status(), { timeout: 5000 })
		.toBe(404);
});

test('9. seats: two people fill the room, the third gets in when one leaves', async ({
	browser
}) => {
	const t = await as(browser, 'theo');
	await openRoom(t, theoRoom);
	const n = await as(browser, 'nora');
	await openRoom(n, theoRoom);
	await expect(t.getByRole('tab', { name: 'People 2 / 2' })).toBeVisible();
	const m = await as(browser, 'mira');
	await m.goto(theoRoom);
	await gone(m, 'full');
	await expect(m.getByText('This room is full (2 of 2).')).toBeVisible();
	await m.getByRole('button', { name: 'Try again' }).click();
	await gone(m, 'full');

	await n.getByRole('link', { name: 'Back to rooms' }).click();
	await expect(t.getByRole('tab', { name: 'People 1 / 2' })).toBeVisible();
	await m.getByRole('button', { name: 'Try again' }).click();
	await expect(m.getByTestId('room')).toBeVisible();
	await expect(t.getByRole('tab', { name: 'People 2 / 2' })).toBeVisible();
});

test('10. the public link: a guest joins, is granted control, stays in the room, and is out after a reset', async ({
	browser
}) => {
	const t = await as(browser, 'theo');
	await openRoom(t, theoRoom);
	await inviteButton(t).click();
	const panel = t.getByTestId('invite-panel');
	await panel.getByRole('switch', { name: 'Public link' }).click();
	const field = panel.getByRole('textbox', { name: 'Public link' });
	await expect(field).toHaveValue(/\/g\/.+/);
	guestLink = await field.inputValue();
	await t.keyboard.press('Escape');

	const g = await as(browser, 'gus');
	await g.goto(guestLink);
	await expect(g.getByRole('heading', { name: 'Theo’s cinema' })).toBeVisible();
	await g.getByRole('button', { name: 'Join' }).click();
	await expect(g.getByLabel('Your name')).toHaveAttribute('aria-invalid', 'true');
	await g.getByLabel('Your name').fill('Gus');
	await g.getByRole('button', { name: 'Join' }).click();
	await expect(g.getByTestId('room')).toBeVisible({ timeout: 20_000 });

	await t.getByRole('tab', { name: /^People/ }).click();
	await expect(row(t, 'Gus').getByText('Guest', { exact: true })).toBeVisible();

	// No control until the owner grants it.
	await g.getByTestId('player').hover();
	const play = g.getByRole('button', { name: /^(Play|Pause)$/ }).first();
	await expect(play).toHaveAttribute('aria-disabled', 'true');
	const glyph = row(t, 'Gus').getByRole('button', { name: 'Player control for Gus' });
	await expect(glyph).toHaveAttribute('aria-pressed', 'false');
	await glyph.click();
	await expect(glyph).toHaveAttribute('aria-pressed', 'true');
	await expect(play).not.toHaveAttribute('aria-disabled', 'true');
	const before = (await probe(t)).playing;
	await blur(g);
	await g.keyboard.press('k');
	await expect.poll(async () => (await probe(t)).playing).toBe(!before);

	// The rest of the site is closed to a guest, and says so.
	for (const url of ['/library', '/']) {
		await g.goto(url);
		await expect(g.getByText(/You joined a room as a guest/)).toBeVisible();
	}
	expect((await g.request.get('/api/library')).status()).toBe(403);
	await g.goto(guestLink);
	await expect(g.getByTestId('room')).toBeVisible({ timeout: 20_000 });

	// Reset: the guest is out and the old link is dead.
	await inviteButton(t).click();
	await panel.getByRole('button', { name: 'Reset link' }).click();
	await t.locator('button[form=confirm-form]').click();
	await gone(g, 'guest_access_off');
	expectRefusal(/^\/api\/guest\//, 404);
	await g.goto(guestLink);
	await expect(g.getByRole('heading', { name: 'This link no longer works' })).toBeVisible();
	if (!(await panel.isVisible())) await inviteButton(t).click();
	await expect(field).not.toHaveValue(guestLink);
	await leave('gus');
	await leave('theo');

	// A plan without public links.
	const n = await as(browser, 'nora');
	noraRoom = await newRoom(n, 'Club night');
	await inviteButton(n).click();
	const sw = n.getByTestId('invite-panel').getByRole('switch', { name: 'Public link' });
	await expect(sw).toBeDisabled();
	await expect(n.getByTestId('public-link-reason')).toContainText(
		'Your plan doesn’t include public links. Included in Movie night.'
	);
});

/* ---- the end of a plan --------------------------------------------------------------------- */

const setPlan = async (a: Page, who: string, plan: string, button: string) => {
	await a.getByRole('button', { name: `Actions for ${who}` }).click();
	await a.getByRole('menuitem', { name: 'Set plan…' }).click();
	const dialog = a.getByRole('dialog');
	await dialog.getByLabel('Plan', { exact: true }).selectOption({ label: plan });
	await dialog.getByRole('button', { name: button }).click();
	await expect(dialog).toHaveCount(0);
};

test('11. a plan ends: rooms pause, nothing is lost, renewing opens them again', async ({
	browser
}) => {
	const t = await as(browser, 'theo');
	await openRoom(t, theoRoom);
	const a = await as(browser, 'admin');
	await a.goto('/admin?tab=users');
	await setPlan(a, 'theo', 'No plan', 'End plan now');
	await expect(a.getByRole('row').filter({ hasText: '@theo' })).toContainText('ended');
	await leave('admin');
	// What is on is not interrupted; coming back is refused.
	await expect(t.getByTestId('room')).toBeVisible();
	await t.reload();
	await gone(t, 'suspended');
	await expect(t.getByText('This room is paused until you renew your plan.')).toBeVisible();
	await expect(t.getByRole('link', { name: 'See plans' })).toBeVisible();

	const n = await as(browser, 'nora');
	await n.goto(theoRoom);
	await gone(n, 'suspended');
	await expect(n.getByText('This room is paused until its owner renews their plan.')).toBeVisible();
	await n.getByRole('link', { name: 'Back to rooms' }).click();
	await expect(n.getByRole('article').filter({ hasText: 'Theo’s cinema' })).toContainText(
		'Paused until its owner renews their plan'
	);
	await leave('nora');

	await t.goto('/');
	await expect(t.getByRole('heading', { name: /^Your Movie night plan ended on/ })).toBeVisible();
	await expect(t.getByRole('article').filter({ hasText: 'Theo’s cinema' })).toContainText(
		'Plan ended — renew to reopen'
	);
	await nav(t, 'Library').click();
	await expect(t.getByRole('button', { name: 'long.mp4', exact: true }).first()).toBeVisible();
	await expect(t.getByTestId('storage-notice')).toContainText('Your plan ended.');

	await nav(t, 'Plans').click();
	await card(t, 'Movie night').getByRole('button', { name: 'Renew' }).click();
	await expect(t.getByText('Waiting for your payment')).toBeVisible();
	await confirmPending(browser);
	await openRoom(t, theoRoom);
});

test('12. the operator’s lists: plan and storage, a plan by hand, closed sign-up', async ({
	browser
}) => {
	const a = await as(browser, 'admin');
	await a.goto('/admin?tab=users');
	const user = (name: string) => a.getByRole('row').filter({ hasText: `@${name}` });
	await expect(user('theo')).toContainText('theo@example.com');
	await expect(user('theo')).toContainText('Movie night');
	await expect(user('theo')).toContainText(/[1-9]\d?(\.\d+)? MB/);
	await expect(user('mira')).toContainText('never ends');
	await setPlan(a, 'mira', 'Film club', 'Set plan');
	await expect(user('mira')).toContainText('Film club');

	await adminTab(a, 'Site').click();
	const open = group(a, 'Sign-up').getByRole('switch', { name: 'Anyone can sign up' });
	await setSwitch(open, false);
	await a.getByRole('button', { name: 'Save Sign-up' }).click();
	await expect(a.getByRole('button', { name: 'Save Sign-up' })).toBeDisabled();

	const v = await as(browser, 'visitor');
	await v.goto('/signup');
	await expect(v.getByRole('heading', { name: 'Sign-up is closed' })).toBeVisible();
	await expect(v.getByLabel('Username')).toHaveCount(0);
	await v.goto('/');
	await expect(v.getByRole('heading', { level: 1 })).toBeVisible();
	await expect(v.getByRole('link', { name: 'Get started' })).toHaveCount(0);

	await setSwitch(open, true);
	await a.getByRole('button', { name: 'Save Sign-up' }).click();
	await expect(a.getByRole('button', { name: 'Save Sign-up' })).toBeDisabled();
	await v.goto('/signup');
	await expect(v.getByLabel('Username')).toBeVisible();
});

test('13. on a phone nothing is wider than the screen', async ({ browser }) => {
	const v = await as(browser, 'visitor', PHONE);
	await v.goto('/');
	await expect(v.locator('#pricing')).toBeVisible();
	await noSidewaysScroll(v, 'landing page');
	await v.goto('/signup');
	await expect(v.getByLabel('Username')).toBeVisible();
	await noSidewaysScroll(v, 'sign-up');
	await leave('visitor');

	const m = await as(browser, 'mira', PHONE);
	await m.goto('/billing');
	await card(m, 'Movie night').getByRole('button', { name: 'Switch' }).click();
	const confirm = m.getByRole('dialog').or(m.getByRole('alertdialog'));
	await expect(confirm).toContainText('Time left on it is not carried over.');
	await confirm.getByRole('button', { name: 'Switch plan' }).click();
	await expect(m.getByText('Waiting for your payment')).toBeVisible();
	await m
		.getByLabel('Payment reference')
		.fill('A-rather-long-transaction-reference-0123456789-'.repeat(4));
	await m.getByRole('button', { name: 'I have paid' }).click();
	await expect(m.getByText('Reference sent')).toBeVisible();
	await noSidewaysScroll(m, 'Plans with a pending order');
	await leave('mira');

	const a = await as(browser, 'admin', PHONE);
	await a.goto('/admin?tab=orders');
	await expect(a.getByRole('button', { name: 'Mark the order of mira paid' })).toBeVisible();
	await noSidewaysScroll(a, 'admin orders');
});

test('14. settings: a new e-mail address, then the account and everything in it is deleted', async ({
	browser
}) => {
	const t = await as(browser, 'theo');
	expectRefusal(/^\/api\/auth\/me$/, 400);
	expectRefusal(/^\/api\/account\/delete$/, 400);
	await t.goto('/settings');
	await t.getByLabel('E-mail address').fill('theo.new@example.com');
	const emailCard = t.locator('form').filter({ has: t.getByLabel('E-mail address') });
	const current = emailCard.getByLabel('Current password', { exact: true });
	const change = emailCard.getByRole('button', { name: 'Change e-mail' });
	await change.click();
	await expect(current).toHaveAccessibleDescription(/current password/);
	await current.fill('not-my-password');
	await change.click();
	await expect(current).toHaveAccessibleDescription(/not correct/);
	await current.fill(PASSWORD);
	await change.click();
	await expect(toast(t, 'E-mail address changed')).toBeVisible();

	// The new address signs in.
	await t.getByRole('button', { name: 'Account menu' }).click();
	await t.getByRole('menuitem', { name: 'Sign out' }).click();
	await expect(t.getByRole('heading', { level: 1 })).toHaveText(/^Watch together/);
	await t.getByRole('link', { name: 'Sign in' }).first().click();
	await t.getByLabel('Username or e-mail').fill('theo.new@example.com');
	await t.getByLabel('Password', { exact: true }).fill(PASSWORD);
	await t.getByRole('button', { name: 'Sign in' }).click();
	await expect(t.getByRole('article').filter({ hasText: 'Theo’s cinema' })).toBeVisible();

	await t.goto('/settings');
	await t.getByRole('button', { name: 'Delete my account' }).click();
	const dialog = t.getByRole('dialog');
	await dialog.getByLabel('Your password').fill('not-my-password');
	await dialog.getByRole('button', { name: 'Delete my account' }).click();
	await expect(dialog.getByLabel('Your password')).toHaveAccessibleDescription(/not correct/);
	await dialog.getByLabel('Your password').fill(PASSWORD);
	await dialog.getByRole('button', { name: 'Delete my account' }).click();
	await expect(t.getByRole('heading', { level: 1 })).toHaveText(/^Watch together/);
	await leave('theo');

	const a = await as(browser, 'admin');
	const req = a.context().request;
	const { users } = await api.get<{ users: { username: string }[] }>(req, '/api/admin/users');
	expect(users.map((u) => u.username).sort()).toEqual(['admin', 'mira', 'nora']);
	expect((await req.get(`/api${theoRoom.replace('/room/', '/rooms/')}`)).status()).toBe(404);
	expect((await req.get(`/api/files/${fileId}`)).status()).toBe(404);
	const stats = await api.get<{ files: number; libraryBytes: number }>(req, '/api/admin/stats');
	expect(stats).toMatchObject({ files: 0, libraryBytes: 0 });
	expect(noraRoom).not.toBe('');
});
