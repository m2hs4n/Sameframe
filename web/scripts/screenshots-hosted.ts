/**
 * Visual check of the hosted edition's public and account pages (docs/HOSTED.md §12.1–12.3)
 * without a backend: every `/api/**` call is answered from the fixtures below.
 *
 *   npm run build && node scripts/screenshots-hosted.ts            # all scenarios
 *   node scripts/screenshots-hosted.ts landing billing             # name filters
 *   SHOTS_DIR=~/shots BASE_URL=http://127.0.0.1:5176 node scripts/screenshots-hosted.ts
 *
 * Serves the production build with `vite preview` on port 5176 unless BASE_URL is set, and
 * drives the system Google Chrome (one page at a time) in the dark theme at 1440×900 and
 * 390×844 (the landing page also at 360 and 768).
 */
import { spawn, type ChildProcess } from 'node:child_process';
import { mkdir } from 'node:fs/promises';
import path from 'node:path';
import { chromium, type Browser, type Page, type Route } from '@playwright/test';
import type {
	Account,
	GuestLookup,
	Order,
	Plan,
	RoomInfo,
	SiteInfo,
	Subscription,
	User
} from '../src/lib/api/types.ts';
import * as fx from './fixtures.ts';

const OUT = path.resolve(process.env.SHOTS_DIR ?? '.screenshots-hosted');
const PORT = 5176;
const filters = process.argv.slice(2);

const NOW = Date.now();
const DAY = 86_400_000;
const GB = 1024 ** 3;

/* ---------------------------------------------------------------- fixtures ------------- */

const plan = (over: Partial<Plan>): Plan => ({
	id: 'p_x',
	name: 'Plan',
	description: '',
	perks: [],
	priceMinor: 0,
	currency: 'USD',
	periodDays: 30,
	storageMb: 0,
	maxViewers: 2,
	maxRooms: 1,
	downloads: false,
	calls: false,
	publicLinks: false,
	visible: true,
	highlight: false,
	sort: 0,
	createdAt: NOW - 30 * DAY,
	...over
});

const PLANS: Plan[] = [
	plan({
		id: 'p_free',
		name: 'Watch',
		description: 'Stream links with one friend.',
		priceMinor: 0,
		periodDays: 0,
		maxViewers: 2,
		maxRooms: 1
	}),
	plan({
		id: 'p_pro',
		name: 'Movie night',
		description: 'Your films, your friends, every week.',
		priceMinor: 500,
		periodDays: 30,
		storageMb: 2048,
		maxViewers: 6,
		maxRooms: 3,
		calls: true,
		publicLinks: true,
		highlight: true,
		perks: ['Room for the whole sofa']
	}),
	plan({
		id: 'p_club',
		name: 'Film club',
		description: 'For groups who watch together a lot.',
		priceMinor: 9900,
		periodDays: 365,
		storageMb: 50 * 1024,
		maxViewers: 20,
		maxRooms: 10,
		downloads: true,
		calls: true,
		publicLinks: true
	})
];

const SITE: SiteInfo = {
	mode: 'hosted',
	version: '0.2.0',
	passwordMinLength: 8,
	siteName: 'Sameframe',
	tagline: 'Watch together, in sync.',
	heroTitle: '',
	heroText: '',
	showGithub: true,
	githubUrl: 'https://github.com/m2hs4n/Sameframe',
	contact: 'hello@sameframe.example',
	signupOpen: true,
	demo: true,
	hasTerms: true,
	hasPrivacy: true,
	payments: { manual: true, stripe: false },
	plans: PLANS,
	paymentInstructions:
		'Transfer the amount to:\nIBAN DE89 3704 0044 0532 0130 00\nAccount holder: Sameframe Hosting\n\nPut the order number in the transfer note.'
};

const user: User = {
	...fx.viewer,
	email: 'ava@example.com',
	guest: false
};

const LIMITS_NONE = {
	storageBytes: 0,
	maxViewers: 0,
	maxRooms: 0,
	downloads: false,
	calls: false,
	publicLinks: false
};

const proSub: Subscription = {
	planId: 'p_pro',
	planName: 'Movie night',
	limits: {
		storageBytes: 2 * GB,
		maxViewers: 6,
		maxRooms: 3,
		downloads: false,
		calls: true,
		publicLinks: true
	},
	startedAt: NOW - 12 * DAY,
	expiresAt: NOW + 18 * DAY,
	active: true
};

const ACCOUNTS = {
	none: {
		email: user.email,
		subscription: null,
		limits: LIMITS_NONE,
		usage: { storageBytes: 0, rooms: 0 }
	},
	active: {
		email: user.email,
		subscription: proSub,
		limits: proSub.limits,
		usage: { storageBytes: 1.24 * GB, rooms: 2 }
	},
	ended: {
		email: user.email,
		subscription: { ...proSub, expiresAt: NOW - 3 * DAY, active: false },
		limits: LIMITS_NONE,
		usage: { storageBytes: 0.8 * GB, rooms: 1 }
	}
} satisfies Record<string, Account>;

const order = (over: Partial<Order>): Order => ({
	id: 'ord_7Hq2Lx9P',
	planId: 'p_pro',
	planName: 'Movie night',
	amountMinor: 500,
	currency: 'USD',
	periodDays: 30,
	provider: 'manual',
	status: 'paid',
	reference: null,
	note: null,
	createdAt: NOW - 40 * DAY,
	paidAt: NOW - 40 * DAY,
	...over
});

const HISTORY: Order[] = [
	order({ id: 'ord_a', createdAt: NOW - 12 * DAY, paidAt: NOW - 12 * DAY, provider: 'manual' }),
	order({
		id: 'ord_b',
		provider: 'voucher',
		amountMinor: 0,
		reference: 'K7QM-2XWD-9HPA-T4RE',
		createdAt: NOW - 42 * DAY,
		paidAt: NOW - 42 * DAY
	}),
	order({
		id: 'ord_c',
		status: 'cancelled',
		planName: 'Film club',
		amountMinor: 9900,
		createdAt: NOW - 60 * DAY,
		paidAt: null
	})
];

const PENDING = order({
	id: 'ord_P4nd1ng9',
	status: 'pending',
	paidAt: null,
	createdAt: NOW - 20 * 60_000,
	reference: null
});

const room = (over: Partial<RoomInfo>): RoomInfo => ({
	...fx.roomsFor(fx.admin).mine[0],
	...over
});

const GUEST: GuestLookup = {
	room: {
		id: 'mv8Kq2xA1z',
		name: 'Friday movie night',
		owner: { id: 'u_kai', name: 'Kai Nakamura', avatarColor: '#d6409f' },
		online: 3,
		capacity: 6
	},
	full: false
};

/* ---------------------------------------------------------------- scenarios ------------ */

type Ctx = {
	me: User | null;
	site?: Partial<SiteInfo>;
	account?: Account;
	orders?: Order[];
	rooms?: { mine: RoomInfo[]; listed: RoomInfo[]; recent: RoomInfo[] };
	guest?: GuestLookup | 'dead';
};

type Viewport = { name: string; width: number; height: number };
const DESKTOP: Viewport = { name: '1440', width: 1440, height: 900 };
const PHONE: Viewport = { name: '390', width: 390, height: 844 };
const SMALL: Viewport = { name: '360', width: 360, height: 740 };
const TABLET: Viewport = { name: '768', width: 768, height: 1024 };

type Scenario = {
	name: string;
	path: string;
	ctx: Ctx;
	viewports?: Viewport[];
	fullPage?: boolean;
	act?: (page: Page) => Promise<void>;
};

const SCENARIOS: Scenario[] = [
	{
		name: 'landing',
		path: '/',
		ctx: { me: null },
		viewports: [DESKTOP, PHONE, SMALL, TABLET],
		fullPage: true
	},
	{
		name: 'landing-faq-open',
		path: '/',
		ctx: { me: null },
		viewports: [DESKTOP],
		act: async (page) => {
			await page.getByText('Do my friends need an account?').click();
			await page.getByRole('heading', { name: 'Questions' }).scrollIntoViewIfNeeded();
			await page.waitForTimeout(200);
		}
	},
	{ name: 'signup', path: '/signup', ctx: { me: null } },
	{
		name: 'signup-errors',
		path: '/signup?demo=1',
		ctx: { me: null },
		viewports: [PHONE],
		act: async (page) => {
			await page.getByLabel('Username').fill('ab');
			await page.getByLabel('E-mail').fill('nope');
			await page.getByRole('button', { name: 'Create account' }).click();
			await page.waitForTimeout(150);
		}
	},
	{ name: 'login-hosted', path: '/login', ctx: { me: null }, viewports: [PHONE] },
	{
		name: 'billing-no-plan',
		path: '/billing',
		ctx: { me: user, account: ACCOUNTS.none, orders: [] },
		fullPage: true
	},
	{
		name: 'billing-active',
		path: '/billing',
		ctx: { me: user, account: ACCOUNTS.active, orders: HISTORY },
		fullPage: true
	},
	{
		name: 'billing-pending',
		path: '/billing',
		ctx: { me: user, account: ACCOUNTS.none, orders: [PENDING, ...HISTORY.slice(2)] },
		fullPage: true
	},
	{
		name: 'billing-switch',
		path: '/billing',
		ctx: { me: user, account: ACCOUNTS.active, orders: HISTORY },
		viewports: [DESKTOP],
		act: async (page) => {
			await page.getByRole('button', { name: 'Switch' }).first().click();
			await page.getByRole('dialog').waitFor();
			await page.waitForTimeout(300);
		}
	},
	{
		name: 'dashboard-no-plan',
		path: '/',
		ctx: {
			me: user,
			account: ACCOUNTS.none,
			rooms: { mine: [], listed: [], recent: fx.roomsFor(fx.viewer).recent }
		},
		fullPage: true
	},
	{
		name: 'dashboard-active',
		path: '/',
		ctx: {
			me: { ...user, canCreateRooms: true },
			account: ACCOUNTS.active,
			rooms: {
				mine: [
					room({
						ownerId: user.id,
						owner: { id: user.id, name: user.displayName, avatarColor: user.avatarColor }
					}),
					room({
						id: 'demo1',
						name: 'Demo room',
						demo: true,
						online: 0,
						ownerId: user.id,
						nowPlaying: null
					})
				],
				listed: [],
				recent: []
			}
		}
	},
	{
		name: 'dashboard-ended',
		path: '/',
		ctx: {
			me: user,
			account: ACCOUNTS.ended,
			rooms: {
				mine: [
					room({
						ownerId: user.id,
						suspended: true,
						online: 0,
						owner: { id: user.id, name: user.displayName, avatarColor: user.avatarColor }
					})
				],
				listed: [],
				recent: fx.roomsFor(fx.viewer).recent
			}
		},
		fullPage: true
	},
	{
		name: 'settings-hosted',
		path: '/settings',
		ctx: { me: user, account: ACCOUNTS.active },
		viewports: [PHONE],
		fullPage: true
	},
	{ name: 'guest-join', path: '/g/Tk9xQ2', ctx: { me: null, guest: GUEST } },
	{
		name: 'guest-full',
		path: '/g/Tk9xQ2',
		ctx: { me: null, guest: { ...GUEST, room: { ...GUEST.room, online: 6 }, full: true } },
		viewports: [PHONE]
	},
	{ name: 'guest-dead', path: '/g/old', ctx: { me: null, guest: 'dead' }, viewports: [PHONE] },
	{ name: 'terms', path: '/terms', ctx: { me: null }, viewports: [PHONE] }
];

/* ---------------------------------------------------------------- mock API ------------- */

function json(route: Route, status: number, body: unknown) {
	return route.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) });
}
function err(route: Route, status: number, code: string, message: string) {
	return json(route, status, { error: { code, message } });
}

const THUMB = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 180"><rect width="320" height="180" fill="#2b3a55"/><circle cx="240" cy="60" r="34" fill="#fff" fill-opacity=".25"/><path d="M0 150 Q80 100 160 140 T320 120 V180 H0Z" fill="#000" fill-opacity=".25"/></svg>`;

const TERMS = `Terms of use

1. Who we are
This service is run by Sameframe Hosting. By creating an account you agree to these terms.

2. What you may upload
Only files you have the right to share with the people in your rooms.

3. Payments
Each purchase covers one period. Nothing renews by itself.`;

async function mockApi(page: Page, ctx: Ctx) {
	const site = { ...SITE, ...ctx.site };
	await page.route(
		(u) => u.pathname.startsWith('/thumbs/'),
		(route) => route.fulfill({ contentType: 'image/svg+xml', body: THUMB })
	);
	await page.route(
		(u) => u.pathname.startsWith('/api/'),
		async (route) => {
			const req = route.request();
			const p = new URL(req.url()).pathname.replace(/^\/api/, '');
			const m = req.method();
			if (p === '/site') return json(route, 200, site);
			if (p === '/meta') return json(route, 200, { version: '0.2.0', passwordMinLength: 8 });
			if (p === '/events') return route.fulfill({ status: 204, body: '' });
			if (p === '/auth/me' && m === 'GET') {
				return ctx.me
					? json(route, 200, { user: ctx.me })
					: err(route, 401, 'unauthorized', 'Sign in first.');
			}
			if (p.startsWith('/site/legal/')) return json(route, 200, { text: TERMS });
			if (p.startsWith('/guest/')) {
				return !ctx.guest || ctx.guest === 'dead'
					? err(route, 404, 'not_found', 'There is no such link.')
					: json(route, 200, ctx.guest);
			}
			if (!ctx.me) return err(route, 401, 'unauthorized', 'Sign in first.');
			if (p === '/account') return json(route, 200, ctx.account ?? ACCOUNTS.none);
			if (p === '/billing/orders' && m === 'GET')
				return json(route, 200, { orders: ctx.orders ?? [] });
			if (p === '/rooms' && m === 'GET') {
				return json(route, 200, ctx.rooms ?? { mine: [], listed: [], recent: [] });
			}
			return err(route, 404, 'not_found', `No fixture for ${m} ${p}`);
		}
	);
}

/* ---------------------------------------------------------------- runner --------------- */

async function waitForServer(url: string, timeoutMs = 60_000) {
	const start = Date.now();
	while (Date.now() - start < timeoutMs) {
		try {
			if ((await fetch(url)).ok) return;
		} catch {
			/* not yet */
		}
		await new Promise((r) => setTimeout(r, 300));
	}
	throw new Error(`Server at ${url} did not start`);
}

async function main() {
	await mkdir(OUT, { recursive: true });
	const base = process.env.BASE_URL ?? `http://127.0.0.1:${PORT}`;
	let server: ChildProcess | null = null;
	const stopServer = () => {
		if (server?.pid) {
			for (const pid of [-server.pid, server.pid]) {
				try {
					process.kill(pid, 'SIGTERM');
				} catch {
					/* already gone */
				}
			}
			server = null;
		}
	};
	process.on('SIGINT', () => {
		stopServer();
		process.exit(130);
	});
	if (!process.env.BASE_URL) {
		server = spawn(
			path.resolve('node_modules/.bin/vite'),
			['preview', '--host', '127.0.0.1', '--port', String(PORT), '--strictPort'],
			{ stdio: 'ignore', detached: true }
		);
	}

	const scenarios = SCENARIOS.filter(
		(s) => !filters.length || filters.some((f) => s.name.includes(f))
	);
	let browser: Browser | null = null;
	let count = 0;
	try {
		if (server) await waitForServer(base);
		browser = await chromium.launch({ channel: 'chrome' });
		for (const s of scenarios) {
			for (const vp of s.viewports ?? [DESKTOP, PHONE]) {
				const context = await browser.newContext({
					viewport: { width: vp.width, height: vp.height },
					deviceScaleFactor: 1,
					hasTouch: vp.width < 640,
					reducedMotion: 'reduce',
					colorScheme: 'dark'
				});
				await context.addInitScript(() => localStorage.setItem('sameframe.theme', 'dark'));
				const page = await context.newPage();
				const errors: string[] = [];
				page.on('pageerror', (e) => errors.push(e.message));
				page.on('console', (msg) => msg.type() === 'error' && errors.push(msg.text()));
				await mockApi(page, s.ctx);
				await page.goto(base + s.path, { waitUntil: 'networkidle' });
				await page.waitForTimeout(300);
				if (s.act) await s.act(page);
				const file = path.join(OUT, `${s.name}--${vp.name}.png`);
				await page.screenshot({ path: file, fullPage: s.fullPage ?? false });
				count++;
				const relevant = errors.filter((e) => !/Failed to load resource/.test(e));
				if (relevant.length) console.warn(`  ! ${s.name} ${vp.name}:`, relevant.join(' | '));
				await context.close();
			}
			console.log(`✓ ${s.name}`);
		}
	} finally {
		await browser?.close();
		stopServer();
	}
	console.log(`${count} screenshots in ${OUT}`);
}

await main();
