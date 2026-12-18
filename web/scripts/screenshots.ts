/**
 * Visual check of the web app without a backend.
 *
 *   npm run screenshots                       # all scenarios → ./.screenshots
 *   npm run screenshots -- login dashboard    # only scenarios whose name contains a filter
 *   SHOTS_DIR=/tmp/shots npm run screenshots
 *   BASE_URL=http://127.0.0.1:5173 npm run screenshots   # reuse a running dev server
 *
 * Starts `vite dev` on port 5173 (unless BASE_URL is set), mocks every `/api/**` call with
 * fixtures that follow docs/PROTOCOL.md, and saves screenshots at 360×740 and 1280×800 in
 * dark and light themes. Uses Playwright's Chromium (`npx playwright install chromium`) and
 * falls back to an installed Google Chrome when that download isn't available.
 */
import { spawn, type ChildProcess } from 'node:child_process';
import { mkdir } from 'node:fs/promises';
import path from 'node:path';
import { chromium, type Browser, type Page, type Route } from '@playwright/test';
import type { User } from '../src/lib/api/types.ts';
import * as fx from './fixtures.ts';

const OUT = path.resolve(process.env.SHOTS_DIR ?? '.screenshots');
const PORT = 5173;
const filters = process.argv.slice(2);

type Viewport = { name: string; width: number; height: number };
const VIEWPORTS: Viewport[] = [
	{ name: 'phone', width: 360, height: 740 },
	{ name: 'desktop', width: 1280, height: 800 }
];
const EXTRA_VIEWPORTS: Viewport[] = [{ name: 'tablet', width: 768, height: 1024 }];
const THEMES = ['dark', 'light'] as const;

type Ctx = { me: User | null; empty?: boolean; inviteValid?: boolean };

type Scenario = {
	name: string;
	path: string;
	ctx: Ctx;
	/** Extra steps after load (open a modal, …). */
	act?: (page: Page, vp: Viewport) => Promise<void>;
	fullPage?: boolean;
	/** Also capture at 768 px. */
	tablet?: boolean;
};

const SCENARIOS: Scenario[] = [
	{ name: 'login', path: '/login?next=%2Froom%2Fabc', ctx: { me: null } },
	{
		name: 'login-error',
		path: '/login',
		ctx: { me: null },
		act: async (page) => {
			await page.getByLabel('Username').fill('mohsen');
			await page.getByLabel('Password', { exact: true }).fill('wrong-password');
			await page.getByRole('button', { name: 'Sign in' }).click();
			await page.getByRole('alert').waitFor();
		}
	},
	{ name: 'invite', path: '/invite/Zq3pN8vLx2kT', ctx: { me: null, inviteValid: true } },
	{ name: 'invite-invalid', path: '/invite/nope', ctx: { me: null, inviteValid: false } },
	{ name: 'dashboard', path: '/', ctx: { me: fx.admin }, fullPage: true, tablet: true },
	{ name: 'dashboard-viewer', path: '/', ctx: { me: fx.viewer }, fullPage: true },
	{ name: 'dashboard-empty', path: '/', ctx: { me: fx.admin, empty: true } },
	{
		name: 'dashboard-new-room',
		path: '/',
		ctx: { me: fx.admin },
		act: async (page) => {
			await page.getByRole('button', { name: 'New room' }).first().click();
			await page.getByRole('dialog').waitFor();
			await page.waitForTimeout(300);
		}
	},
	{
		name: 'dashboard-card-menu',
		path: '/',
		ctx: { me: fx.admin },
		act: async (page) => {
			await page.getByRole('button', { name: 'Room options for Movie night' }).click();
			await page.waitForTimeout(350);
		}
	},
	{
		name: 'dashboard-delete',
		path: '/',
		ctx: { me: fx.admin },
		act: async (page) => {
			await page.getByRole('button', { name: 'Room options for Movie night' }).click();
			await page.waitForTimeout(250);
			await page
				.getByRole(page.viewportSize()!.width < 640 ? 'button' : 'menuitem', { name: 'Delete' })
				.click();
			await page.getByRole('dialog', { name: /^Delete/ }).waitFor();
			await page.waitForTimeout(350);
		}
	},
	{
		name: 'user-menu',
		path: '/',
		ctx: { me: fx.admin },
		act: async (page) => {
			await page.getByRole('button', { name: 'Account menu' }).click();
			await page.waitForTimeout(350);
		}
	},
	{ name: 'admin-users', path: '/admin', ctx: { me: fx.admin }, fullPage: true, tablet: true },
	{ name: 'admin-invites', path: '/admin?tab=invites', ctx: { me: fx.admin }, fullPage: true },
	{ name: 'admin-system', path: '/admin?tab=system', ctx: { me: fx.admin }, fullPage: true },
	{
		name: 'admin-new-user',
		path: '/admin',
		ctx: { me: fx.admin },
		act: async (page) => {
			await page.getByRole('button', { name: 'New user' }).click();
			await page.getByRole('dialog').waitFor();
			await page.waitForTimeout(300);
		}
	},
	{
		name: 'admin-new-invite',
		path: '/admin?tab=invites',
		ctx: { me: fx.admin },
		act: async (page) => {
			await page.getByRole('button', { name: 'New invite' }).click();
			await page.getByRole('dialog').waitFor();
			await page.getByRole('button', { name: 'Create invite' }).click();
			await page.getByText('Invite link').first().waitFor();
			await page.waitForTimeout(300);
		}
	},
	{ name: 'admin-forbidden', path: '/admin', ctx: { me: fx.viewer } },
	{ name: 'settings', path: '/settings', ctx: { me: fx.admin }, fullPage: true },
	{ name: 'library-placeholder', path: '/library', ctx: { me: fx.viewer } },
	{ name: 'room-placeholder', path: '/room/mv8Kq2xA1z', ctx: { me: fx.admin } },
	{ name: 'not-found', path: '/does/not/exist', ctx: { me: fx.admin } }
];

/* ---------------------------------------------------------------------------------------- */

function json(route: Route, status: number, body: unknown) {
	return route.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) });
}

function err(route: Route, status: number, code: string, message: string) {
	return json(route, status, { error: { code, message } });
}

const THUMB = (a: string, b: string) =>
	`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 180"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient></defs><rect width="320" height="180" fill="url(#g)"/><circle cx="240" cy="60" r="34" fill="#fff" fill-opacity=".25"/><path d="M0 150 Q80 100 160 140 T320 120 V180 H0Z" fill="#000" fill-opacity=".25"/></svg>`;

async function mockApi(page: Page, ctx: Ctx) {
	const state = { users: structuredClone(fx.users), invites: structuredClone(fx.invites) };

	await page.route(
		(u) => u.pathname.startsWith('/thumbs/'),
		(route) =>
			route.fulfill({
				contentType: 'image/svg+xml',
				body: route.request().url().includes('f1')
					? THUMB('#e5484d', '#3e1212')
					: THUMB('#46a758', '#0b3d2e')
			})
	);

	await page.route(
		(u) => u.pathname.startsWith('/api/'),
		async (route) => {
			const req = route.request();
			const url = new URL(req.url());
			const p = url.pathname.replace(/^\/api/, '');
			const m = req.method();
			const body = req.postData() ? (JSON.parse(req.postData()!) as Record<string, unknown>) : {};

			if (p === '/events') return route.fulfill({ status: 204, body: '' });
			if (p === '/health') return json(route, 200, { status: 'ok', version: '0.1.0' });

			if (p === '/auth/me' && m === 'GET') {
				return ctx.me
					? json(route, 200, { user: ctx.me })
					: err(route, 401, 'unauthorized', 'Sign in first.');
			}
			if (p === '/auth/me' && m === 'PATCH')
				return json(route, 200, { user: { ...ctx.me, ...body } });
			if (p === '/auth/login') {
				return body.password === 'wrong-password'
					? err(route, 401, 'unauthorized', 'Wrong username or password.')
					: json(route, 200, { user: fx.admin });
			}
			if (p === '/auth/logout') return route.fulfill({ status: 204 });
			if (p === '/auth/password') return route.fulfill({ status: 204 });
			if (p.startsWith('/invites/')) return json(route, 200, { valid: !!ctx.inviteValid });

			if (!ctx.me) return err(route, 401, 'unauthorized', 'Sign in first.');

			if (p === '/rooms' && m === 'GET') {
				return json(
					route,
					200,
					ctx.empty ? { mine: [], listed: [], recent: [] } : fx.roomsFor(ctx.me)
				);
			}
			if (p === '/admin/users' && m === 'GET') return json(route, 200, { users: state.users });
			if (p.startsWith('/admin/users/') && m === 'PATCH') {
				const id = p.split('/').pop();
				const u = state.users.find((x) => x.id === id)!;
				Object.assign(u, body);
				return json(route, 200, { user: u });
			}
			if (p === '/admin/invites' && m === 'GET')
				return json(route, 200, { invites: state.invites });
			if (p === '/admin/invites' && m === 'POST') {
				const invite = {
					code: 'N3wInv1teCd',
					maxUses: 1,
					uses: 0,
					expiresAt: Date.now() + 7 * 24 * 3600_000,
					createdAt: Date.now(),
					canCreateRooms: true,
					canUpload: false,
					canDownload: false,
					canManageLibrary: false,
					...body
				};
				return json(route, 201, { invite });
			}
			if (p === '/admin/stats') return json(route, 200, fx.stats);
			return err(route, 404, 'not_found', 'Not found.');
		}
	);
}

async function waitForServer(url: string, timeoutMs = 60_000) {
	const start = Date.now();
	while (Date.now() - start < timeoutMs) {
		try {
			const res = await fetch(url);
			if (res.ok) return;
		} catch {
			/* not yet */
		}
		await new Promise((r) => setTimeout(r, 300));
	}
	throw new Error(`Server at ${url} did not start`);
}

async function main() {
	await mkdir(OUT, { recursive: true });
	let server: ChildProcess | null = null;
	const base = process.env.BASE_URL ?? `http://127.0.0.1:${PORT}`;
	const stopServer = () => {
		if (server?.pid) {
			try {
				process.kill(-server.pid, 'SIGTERM');
			} catch {
				/* already gone */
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
			'npx',
			['vite', 'dev', '--host', '127.0.0.1', '--port', String(PORT), '--strictPort'],
			{
				stdio: 'ignore',
				detached: true
			}
		);
	}

	const scenarios = SCENARIOS.filter(
		(s) => !filters.length || filters.some((f) => s.name.includes(f))
	);
	let count = 0;
	let browser: Browser | null = null;
	try {
		if (server) await waitForServer(base);
		browser = await chromium.launch().catch(() => chromium.launch({ channel: 'chrome' }));

		// Warm-up: Vite discovers and optimises dependencies on first visit and may force a
		// reload; visit every route once so the real captures are stable.
		{
			const warm = await browser.newPage();
			await mockApi(warm, { me: fx.admin, inviteValid: true });
			for (const p of new Set(scenarios.map((s) => s.path))) {
				await warm.goto(base + p, { waitUntil: 'networkidle' }).catch(() => {});
			}
			await warm.waitForTimeout(1500);
			await warm.close();
		}
		for (const s of scenarios) {
			const viewports = s.tablet ? [...VIEWPORTS, ...EXTRA_VIEWPORTS] : VIEWPORTS;
			for (const vp of viewports) {
				for (const theme of THEMES) {
					const context = await browser.newContext({
						viewport: { width: vp.width, height: vp.height },
						deviceScaleFactor: 1,
						hasTouch: vp.name === 'phone',
						reducedMotion: 'reduce'
					});
					await context.addInitScript((t) => localStorage.setItem('sameframe.theme', t), theme);
					const page = await context.newPage();
					const errors: string[] = [];
					page.on('pageerror', (e) => errors.push(e.message));
					page.on('console', (msg) => msg.type() === 'error' && errors.push(msg.text()));
					await mockApi(page, s.ctx);
					await page.goto(base + s.path, { waitUntil: 'networkidle' });
					await page.waitForTimeout(250);
					if (s.act) await s.act(page, vp);
					const file = path.join(OUT, `${s.name}--${vp.name}--${theme}.png`);
					await page.screenshot({ path: file, fullPage: s.fullPage ?? false });
					count++;
					const relevant = errors.filter((e) => !/events|Failed to load resource/.test(e));
					if (relevant.length)
						console.warn(`  ! ${s.name} ${vp.name} ${theme}:`, relevant.join(' | '));
					await context.close();
				}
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
