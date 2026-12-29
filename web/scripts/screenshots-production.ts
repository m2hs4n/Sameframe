/**
 * Visual check of the production edition's pages (docs/PRODUCTION.md §12)
 * without a backend: every `/api/**` call and the room's WebSocket are answered from the
 * fixtures below.
 *
 *   npm run build && node scripts/screenshots-production.ts            # all scenarios
 *   node scripts/screenshots-production.ts landing billing             # name filters
 *   SHOTS_DIR=~/shots BASE_URL=http://127.0.0.1:5176 node scripts/screenshots-production.ts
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
	AdminStats,
	AdminUser,
	GuestLookup,
	HelloMessage,
	LibraryFile,
	Member,
	Order,
	Plan,
	RoomInfo,
	SiteInfo,
	SiteSettings,
	Subscription,
	User,
	UserRef,
	Voucher
} from '../src/lib/api/types.ts';
import * as fx from './fixtures.ts';
import * as lib from './library-fixtures.ts';

const OUT = path.resolve(process.env.SHOTS_DIR ?? '.screenshots-production');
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
	mode: 'production',
	edition: 'production',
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
	guestLinks: true
};

const INSTRUCTIONS =
	'Transfer the amount to:\nIBAN DE89 3704 0044 0532 0130 00\nAccount holder: Sameframe Hosting\n\nPut the order number in the transfer note.';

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
		usage: { storageBytes: 0, rooms: 0 },
		paymentInstructions: INSTRUCTIONS
	},
	active: {
		email: user.email,
		subscription: proSub,
		limits: proSub.limits,
		usage: { storageBytes: 1.24 * GB, rooms: 2 },
		paymentInstructions: INSTRUCTIONS
	},
	ended: {
		email: user.email,
		subscription: { ...proSub, expiresAt: NOW - 3 * DAY, active: false },
		limits: LIMITS_NONE,
		usage: { storageBytes: 0.8 * GB, rooms: 1 },
		paymentInstructions: INSTRUCTIONS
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

/* ---- admin ---- */

const SETTINGS: SiteSettings = {
	siteName: 'Sameframe',
	tagline: 'Watch together, in sync.',
	heroTitle: '',
	heroText: '',
	contact: 'hello@sameframe.example',
	signupOpen: true,
	manualPayments: true,
	paymentInstructions: INSTRUCTIONS,
	showGithub: true,
	guestLinks: true,
	demo: { enabled: true, media: { kind: 'url', url: 'https://example.com/demo.mp4' }, seats: 2 },
	terms: '',
	privacy: ''
};

const ADMIN_PLANS: Plan[] = [
	{ ...PLANS[0], subscribers: 41 },
	{ ...PLANS[1], subscribers: 17 },
	{ ...PLANS[2], subscribers: 3 },
	plan({
		id: 'p_old',
		name: 'Launch offer',
		priceMinor: 300,
		storageMb: 1024,
		visible: false,
		sort: 9,
		subscribers: 0
	})
];

const buyer = (id: string, name: string, username: string, email: string) => ({
	id,
	name,
	username,
	email,
	avatarColor: '#3e63dd'
});
const ADMIN_ORDERS: Order[] = [
	order({
		id: 'ord_1',
		status: 'pending',
		paidAt: null,
		createdAt: NOW - 12 * 60_000,
		reference: 'Transfer from A. Stone, Tuesday',
		user: buyer('u_ava', 'Ava Stone', 'ava.stone', 'ava@example.com')
	}),
	order({
		id: 'ord_2',
		status: 'pending',
		paidAt: null,
		planName: 'Film club',
		amountMinor: 9900,
		periodDays: 365,
		createdAt: NOW - 5 * 3_600_000,
		user: buyer('u_kai', 'Kai Nakamura-Whitfield the Third', 'kai_n', 'kai@example.com')
	}),
	order({
		id: 'ord_3',
		provider: 'voucher',
		amountMinor: 0,
		reference: 'K7QM-2XWD-9HPA-T4RE',
		createdAt: NOW - 2 * DAY,
		user: buyer('u_sam', 'Sam Rivera', 'sam', 'sam@example.com')
	}),
	order({
		id: 'ord_4',
		status: 'cancelled',
		paidAt: null,
		note: 'Paid twice by mistake',
		createdAt: NOW - 9 * DAY,
		user: buyer('u_sam', 'Sam Rivera', 'sam', 'sam@example.com')
	})
];

const voucher = (code: string, over: Partial<Voucher> = {}): Voucher => ({
	code,
	planId: 'p_pro',
	planName: 'Movie night',
	periodDays: null,
	maxUses: 1,
	uses: 0,
	expiresAt: null,
	note: null,
	createdAt: NOW - DAY,
	...over
});
const VOUCHERS: Voucher[] = [
	voucher('K7QM-2XWD-9HPA-T4RE', { uses: 1, note: 'Sam, birthday' }),
	voucher('PX3N-8FJV-C6YT-HM2A', { maxUses: 50, uses: 12, expiresAt: NOW + 20 * DAY }),
	voucher('WD5R-K9TC-3QEB-7NXV', { periodDays: 0, expiresAt: NOW - 2 * DAY })
];
const BATCH = ['A7KM-3PXD-9WQT-H2RE', 'C4NB-8VJY-6FTM-K3XA', 'E9RT-2HQW-7DPC-N5VM'];

const ADMIN_USERS: AdminUser[] = fx.users.map((u) => ({
	...u,
	email: `${u.username}@example.com`,
	storageBytes: { u_admin: 38 * GB, u_ava: 1.24 * GB, u_sam: 0.8 * GB }[u.id] ?? 0,
	subscription:
		u.id === 'u_ava'
			? proSub
			: u.id === 'u_sam'
				? { ...proSub, expiresAt: NOW - 3 * DAY, active: false }
				: u.id === 'u_kai'
					? { ...proSub, planName: 'Watch', expiresAt: null }
					: null
}));

const STATS: AdminStats = {
	...fx.stats,
	mode: 'production',
	publicUrl: true,
	subscribers: 61,
	pendingOrders: 2,
	guests: 4,
	revenue: [
		{ currency: 'EUR', last30Minor: 0, totalMinor: 4500 },
		{ currency: 'USD', last30Minor: 18_400, totalMinor: 96_250 }
	]
};

/* ---- room ---- */

const ref = (u: User): UserRef => ({ id: u.id, name: u.displayName, avatarColor: u.avatarColor });
const allPerms = { control: true, queue: true, chat: true, call: true };
const noOverrides = { control: null, queue: null, chat: null, call: null };
const member = (who: UserRef, over: Partial<Member> = {}): Member => ({
	user: who,
	role: 'member',
	isAdmin: false,
	perms: allPerms,
	overrides: noOverrides,
	status: 'ready',
	connections: 1,
	...over
});
const guestRef = (id: string, name: string, avatarColor: string): UserRef => ({
	id,
	name,
	avatarColor,
	guest: true
});
const guestPerms = { ...allPerms, control: false, queue: false };

const MEMBERS: Member[] = [
	member(ref(user), { role: 'owner' }),
	member(guestRef('g_1', 'Lina', '#46a758'), { perms: guestPerms }),
	member(guestRef('g_2', 'Uncle Theo', '#d6409f'), { perms: guestPerms })
];

const LINK = '/g/Tk9xQ2mW7rB4nV8c';
const myRoom = (over: Partial<RoomInfo> = {}): RoomInfo => {
	const base = room({ ownerId: user.id, owner: ref(user), capacity: 5, guestLink: LINK });
	return { ...base, settings: { ...base.settings, guestAccess: true }, ...over };
};

function hello(info: RoomInfo, me: User, members: Member[]): HelloMessage {
	const self = members.find((m) => m.user.id === me.id) ?? member(ref(me));
	return {
		t: 'hello',
		self: { userId: me.id, role: self.role, isAdmin: self.isAdmin, perms: self.perms },
		room: { id: info.id, name: info.name, ownerId: info.ownerId, settings: info.settings },
		members,
		playback: { media: null, playing: false, position: 0, rate: 1, at: NOW, seq: 1 },
		queue: [],
		chat: info.demo
			? []
			: [
					{ id: 'c1', kind: 'system', user: null, text: 'Lina joined', at: NOW - 120_000 },
					{
						id: 'c2',
						kind: 'user',
						user: MEMBERS[1].user,
						text: 'Hi! Which one are we watching?',
						at: NOW - 60_000
					}
				],
		bans: [],
		call: { peers: [], max: 8 },
		now: Date.now()
	};
}

const guestUser: User = {
	...fx.viewer,
	id: 'g_1',
	username: 'guest-1',
	displayName: 'Lina',
	avatarColor: '#46a758',
	email: null,
	guest: true,
	guestRoomId: 'mv8Kq2xA1z'
};

const withStorage = (used: number): Account => ({
	...ACCOUNTS.active,
	usage: { storageBytes: used, rooms: 1 }
});
const streaming: Account = {
	...ACCOUNTS.active,
	subscription: {
		...proSub,
		planName: 'Watch',
		limits: { ...proSub.limits, storageBytes: 0 }
	},
	limits: { ...proSub.limits, storageBytes: 0 },
	usage: { storageBytes: 0, rooms: 1 }
};

/* ---------------------------------------------------------------- scenarios ------------ */

type Ctx = {
	me: User | null;
	site?: Partial<SiteInfo>;
	account?: Account;
	orders?: Order[];
	rooms?: { mine: RoomInfo[]; listed: RoomInfo[]; recent: RoomInfo[] };
	guest?: GuestLookup | 'dead';
	settings?: Partial<SiteSettings>;
	files?: LibraryFile[];
	/** `GET /rooms/:id` and, unless blocked, the room's socket. */
	room?: { info: RoomInfo; full?: boolean; members?: Member[] };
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

const uploader: User = { ...user, canUpload: true, canCreateRooms: true };
const PRIVATE: Partial<SiteInfo> = { mode: 'private', plans: [], tagline: '' };
const adminCtx: Ctx = { me: fx.admin };
const roomPath = '/room/mv8Kq2xA1z';
const dialog = async (page: Page) => {
	await page.locator('[role=dialog][data-state=open]').first().waitFor();
	await page.waitForTimeout(300);
};

const SCENARIOS: Scenario[] = [
	{ name: 'admin-overview', path: '/admin', ctx: adminCtx, fullPage: true },
	{ name: 'admin-users', path: '/admin?tab=users', ctx: adminCtx, fullPage: true },
	{
		name: 'admin-set-plan',
		path: '/admin?tab=users',
		ctx: adminCtx,
		act: async (page) => {
			await page
				.getByRole('button', { name: /Ava Stone/ })
				.filter({ visible: true })
				.first()
				.click();
			await page.getByText('Set plan…').click();
			await dialog(page);
			await page.getByText('On a date').click();
			await page.waitForTimeout(150);
		}
	},
	{
		name: 'admin-user-form',
		path: '/admin?tab=users',
		ctx: adminCtx,
		viewports: [DESKTOP],
		act: async (page) => {
			await page
				.getByRole('button', { name: /Ava Stone/ })
				.filter({ visible: true })
				.first()
				.click();
			await page.getByRole('menuitem', { name: /Edit/ }).click();
			await dialog(page);
		}
	},
	{ name: 'admin-plans', path: '/admin?tab=plans', ctx: adminCtx, fullPage: true },
	{
		name: 'admin-plan-editor',
		path: '/admin?tab=plans',
		ctx: adminCtx,
		act: async (page) => {
			await page
				.getByRole('button', { name: 'Actions for Movie night' })
				.filter({ visible: true })
				.click();
			await page.getByText('Edit', { exact: true }).click();
			await dialog(page);
		}
	},
	{
		name: 'admin-plan-in-use',
		path: '/admin?tab=plans',
		ctx: adminCtx,
		viewports: [PHONE],
		act: async (page) => {
			await page
				.getByRole('button', { name: 'Actions for Movie night' })
				.filter({ visible: true })
				.click();
			await page.getByText('Delete', { exact: true }).click();
			await page.getByText('is in use').waitFor();
			await page.waitForTimeout(300);
		}
	},
	{ name: 'admin-orders', path: '/admin?tab=orders', ctx: adminCtx, fullPage: true },
	{
		name: 'admin-order-paid',
		path: '/admin?tab=orders',
		ctx: adminCtx,
		viewports: [DESKTOP],
		act: async (page) => {
			await page
				.getByRole('button', { name: /^Mark the order of Ava/ })
				.filter({ visible: true })
				.click();
			await dialog(page);
		}
	},
	{
		name: 'admin-codes',
		path: '/admin?tab=codes',
		ctx: adminCtx,
		fullPage: true,
		act: async (page) => {
			await page.getByRole('button', { name: 'Generate codes' }).click();
			await dialog(page);
			await page.getByLabel('How many codes').fill('3');
			await page.getByRole('button', { name: 'Generate', exact: true }).click();
			await page.getByTestId('code-batch').waitFor();
			await page.waitForTimeout(300);
		}
	},
	{ name: 'admin-site', path: '/admin?tab=site', ctx: adminCtx, fullPage: true },
	{
		name: 'admin-site-error',
		path: '/admin',
		ctx: adminCtx,
		viewports: [DESKTOP],
		act: async (page) => {
			// From the checklist to the group it is about, then a save the server refuses.
			await page.getByRole('button', { name: 'Set up: Terms and privacy' }).click();
			await page.getByLabel('Tagline').fill('Refused');
			await page.getByRole('button', { name: 'Save Identity' }).click();
			await page.getByRole('alert').waitFor();
		}
	},
	{
		name: 'admin-demo-picker',
		path: '/admin?tab=site',
		ctx: { ...adminCtx, files: lib.files().slice(0, 6) },
		viewports: [DESKTOP],
		act: async (page) => {
			await page.getByText('My library', { exact: true }).click();
			await page.getByRole('button', { name: 'Choose from my library' }).click();
			await dialog(page);
			await page.getByText('Big Buck Bunny').last().click();
			await page.getByRole('button', { name: 'Use as the demo' }).click();
			await page.getByRole('dialog').waitFor({ state: 'detached' });
			await page.getByRole('button', { name: 'Save Demo' }).scrollIntoViewIfNeeded();
			await page.waitForTimeout(300);
		}
	},
	{
		name: 'admin-site-private',
		path: '/admin?tab=site',
		ctx: { ...adminCtx, site: PRIVATE },
		fullPage: true
	},
	{
		name: 'library-storage',
		path: '/library',
		ctx: { me: uploader, account: withStorage(1.24 * GB), files: lib.files().slice(0, 6) }
	},
	{
		name: 'library-full',
		path: '/library',
		ctx: { me: uploader, account: withStorage(2 * GB), files: lib.files().slice(0, 6) }
	},
	{
		name: 'downloads-quota',
		path: '/downloads',
		ctx: { me: { ...uploader, canDownload: true }, account: withStorage(1.9 * GB) },
		act: async (page) => {
			await page.getByRole('textbox').first().fill('https://example.com/film.mp4');
			await page.keyboard.press('Enter');
			await page.waitForTimeout(500);
			await page
				.getByRole('button', { name: /^Download/ })
				.first()
				.click();
			await page.getByTestId('plan-notice').waitFor();
		}
	},
	{
		name: 'private-library',
		path: '/library',
		ctx: { me: uploader, site: PRIVATE, files: lib.files().slice(0, 3) },
		viewports: [DESKTOP]
	},
	{
		name: 'private-room',
		path: roomPath,
		ctx: {
			me: uploader,
			site: PRIVATE,
			room: {
				info: myRoom({
					capacity: null,
					guestLink: null,
					settings: { ...myRoom().settings, guestAccess: false }
				}),
				members: [MEMBERS[0], member(ref(fx.users[2]))]
			}
		},
		viewports: [DESKTOP]
	},
	{
		name: 'private-users',
		path: '/admin',
		ctx: { me: fx.admin, site: PRIVATE },
		viewports: [DESKTOP]
	},
	{ name: 'library-streaming', path: '/library', ctx: { me: user, account: streaming, files: [] } },
	{
		name: 'room-share',
		path: roomPath,
		ctx: {
			me: uploader,
			account: ACCOUNTS.active,
			room: { info: myRoom(), members: MEMBERS }
		},
		act: async (page) => {
			const invite = page.getByRole('button', { name: 'Invite', exact: true });
			if (await invite.isVisible()) await invite.click();
			else {
				await page.getByTestId('room-topbar').getByRole('button').last().click();
				await page.getByText('Invite people…').click();
			}
			await page.waitForTimeout(400);
		}
	},
	{
		name: 'room-guests',
		path: roomPath,
		ctx: {
			me: uploader,
			account: ACCOUNTS.active,
			room: { info: myRoom(), members: MEMBERS }
		},
		act: async (page) => {
			await page.getByRole('tab', { name: /People/ }).click();
			await page.waitForTimeout(300);
		}
	},
	{
		name: 'room-as-guest',
		path: roomPath,
		ctx: { me: guestUser, room: { info: myRoom(), members: MEMBERS } },
		viewports: [PHONE]
	},
	{
		name: 'room-full',
		path: roomPath,
		ctx: {
			me: { ...user, id: 'u_other' },
			room: { info: myRoom({ online: 5 }), full: true }
		}
	},
	{
		name: 'room-suspended-owner',
		path: roomPath,
		ctx: { me: user, account: ACCOUNTS.ended, room: { info: myRoom({ suspended: true }) } }
	},
	{
		name: 'room-suspended',
		path: roomPath,
		ctx: { me: { ...user, id: 'u_other' }, room: { info: myRoom({ suspended: true }) } },
		viewports: [DESKTOP]
	},
	{
		name: 'room-demo',
		path: roomPath,
		ctx: {
			me: user,
			account: ACCOUNTS.none,
			room: {
				info: myRoom({
					name: 'Demo room',
					demo: true,
					capacity: 2,
					guestLink: null,
					calls: false,
					settings: { ...myRoom().settings, guestAccess: false }
				}),
				members: [MEMBERS[0]]
			}
		}
	},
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
	{ name: 'login-production', path: '/login', ctx: { me: null }, viewports: [PHONE] },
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
		name: 'settings-production',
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
	const { me, room: r } = ctx;
	if (me && r) {
		await page.routeWebSocket(/\/api\/rooms\/[^/]+\/ws/, (ws) => {
			ws.onMessage((data) => {
				const msg = JSON.parse(String(data)) as { t: string; c?: number };
				if (msg.t === 'ping') ws.send(JSON.stringify({ t: 'pong', c: msg.c, s: Date.now() }));
			});
			ws.send(JSON.stringify(hello(r.info, me, r.members ?? [])));
		});
	}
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
			if (p === '/admin/site' && m === 'PATCH') {
				return json(route, 400, {
					error: {
						code: 'bad_request',
						message: 'tagline: at most 120 characters on one line.',
						field: 'tagline'
					}
				});
			}
			if (p === '/admin/site') {
				return json(route, 200, { settings: { ...SETTINGS, ...ctx.settings } });
			}
			if (p === '/admin/plans') return json(route, 200, { plans: ADMIN_PLANS });
			if (p === '/admin/users') return json(route, 200, { users: ADMIN_USERS });
			if (p === '/admin/invites') return json(route, 200, { invites: fx.invites });
			if (p === '/admin/stats') return json(route, 200, STATS);
			if (p === '/admin/orders') {
				const status = new URL(req.url()).searchParams.get('status');
				const orders = ADMIN_ORDERS.filter((o) => !status || o.status === status);
				return json(route, 200, { orders });
			}
			if (p === '/admin/vouchers') {
				const vouchers =
					m === 'POST' ? BATCH.map((c) => voucher(c, { createdAt: Date.now() })) : VOUCHERS;
				return json(route, 200, { vouchers });
			}
			if (p === '/downloads') {
				return m === 'POST'
					? err(route, 413, 'quota_exceeded', 'This file needs 700 MB; 102 MB are free.')
					: json(route, 200, { downloads: [] });
			}
			if (p === '/downloads/probe') {
				return json(route, 200, {
					title: 'film.mp4',
					thumbnail: null,
					duration: null,
					isVideo: true,
					extractor: null
				});
			}
			if (p === '/library') {
				return json(route, 200, {
					folder: null,
					breadcrumbs: [],
					folders: [],
					files: ctx.files ?? []
				});
			}
			if (p === '/library/folders') return json(route, 200, { folders: [] });
			if (/^\/files\/[^/]+\/thumb$/.test(p)) {
				return route.fulfill({ contentType: 'image/svg+xml', body: THUMB });
			}
			if (ctx.room && p === `/rooms/${ctx.room.info.id}`) {
				return json(route, 200, {
					room: ctx.room.info,
					banned: false,
					full: ctx.room.full ?? false
				});
			}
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
