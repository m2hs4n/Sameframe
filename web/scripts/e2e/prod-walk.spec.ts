/**
 * Production walk: signs in and visits every page and major state of the app while
 * collecting Content-Security-Policy violations, page errors, console errors and failed
 * requests. Meant for the backend serving the built SPA (`SAMEFRAME_STATIC_DIR`), where the
 * real CSP, cookies, origin check, precompressed assets and the SPA fallback apply:
 *
 *   E2E_BASE_URL=http://127.0.0.1:8080 E2E_MEDIA_URL=http://127.0.0.1:18181 \
 *   E2E_MEDIA_DIR=/path/to/media npm run test:e2e -- prod-walk
 *
 * Media as for room-sync.spec.ts, plus `hls/index.m3u8` (+ segments) on the media server.
 * `E2E_LIVE=1` adds a public HLS stream and a YouTube video. Pass criterion: zero CSP
 * violations and zero unexpected errors.
 */
import path from 'node:path';
import {
	expect,
	test,
	type Browser,
	type BrowserContext,
	type Page,
	type Request
} from '@playwright/test';
import { api, env, login, newE2EContext, probe, uploadLibraryFile } from './helpers';

test.describe.configure({ mode: 'serial' });
test.skip(!env.mediaDir, 'E2E_MEDIA_DIR not set');

const LIVE = !!process.env.E2E_LIVE;
const YT = process.env.E2E_YOUTUBE_URL ?? 'https://www.youtube.com/watch?v=aqz-KE-bpKQ';
const HLS_LIVE = process.env.E2E_HLS_URL ?? 'https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8';
const VIEWPORT = { width: 1280, height: 800 };
const origin = new URL(env.base).origin;

/* ---- problem collection ---------------------------------------------------------------- */

const csp: string[] = [];
const problems: string[] = [];
let step = 'start';

/** Expected non-2xx answers of our own API (e.g. "not signed in yet"). */
const EXPECTED_STATUS: [RegExp, number][] = [
	[/^\/api\/auth\/me$/, 401],
	// The downloads step probes a private address (refused, or no yt-dlp installed).
	[/^\/api\/downloads\/probe$/, 400]
];

function isAborted(r: Request, failure: string) {
	// Media elements and hls.js cancel range/segment requests whenever they seek or switch;
	// navigations and reloads cancel the SSE stream.
	return (
		failure.includes('ERR_ABORTED') &&
		(['media', 'xhr', 'fetch', 'other'].includes(r.resourceType()) ||
			new URL(r.url()).pathname === '/api/events')
	);
}

async function watch(ctx: BrowserContext) {
	await ctx.exposeBinding('__reportCsp', ({ frame }, v: string) => {
		csp.push(`[${step}] ${v} (in ${frame.url()})`);
	});
	await ctx.addInitScript(() => {
		// Chrome ≥ 141 plays HLS natively; with this flag the player takes the hls.js path
		// (Firefox's) so that hls.js (MediaSource, blob: media URL) runs under the real CSP too.
		if (location.origin !== 'null' && sessionStorage.getItem('e2e.hlsjs') === '1') {
			const proto = HTMLMediaElement.prototype;
			const canPlay = Object.getOwnPropertyDescriptor(proto, 'canPlayType')!.value as (
				this: HTMLMediaElement,
				type: string
			) => CanPlayTypeResult;
			proto.canPlayType = function (type: string) {
				return /mpegurl/i.test(type) ? '' : canPlay.call(this, type);
			};
		}
		document.addEventListener('securitypolicyviolation', (e) => {
			const w = window as unknown as { __reportCsp?: (v: string) => void };
			w.__reportCsp?.(
				`${e.effectiveDirective} blocked ${e.blockedURI || '(inline)'} at ${e.sourceFile}:${e.lineNumber} sample=${e.sample}`
			);
		});
	});
	const attach = (page: Page) => {
		page.on('pageerror', (e) => problems.push(`[${step}] pageerror: ${e.message}`));
		page.on('console', (m) => {
			const text = m.text();
			if (/Refused to|Content.Security.Policy/i.test(text)) {
				csp.push(`[${step}] console: ${text}`);
				return;
			}
			if (m.type() !== 'error') return;
			const url = m.location().url ?? '';
			// Third-party frames (the YouTube embed) log their own noise; ours is what counts.
			if (url && !url.startsWith(origin)) return;
			// The browser logs every failed response; those are judged below by status.
			if (/Failed to load resource/.test(text)) return;
			problems.push(`[${step}] console.error: ${text}`);
		});
		page.on('requestfailed', (r) => {
			const failure = r.failure()?.errorText ?? '';
			if (isAborted(r, failure)) return;
			if (!r.url().startsWith(origin) && !r.url().startsWith(env.media)) return;
			problems.push(`[${step}] request failed: ${r.method()} ${r.url()} ${failure}`);
		});
		page.on('response', (r) => {
			if (!r.url().startsWith(origin) || r.status() < 400) return;
			const path = new URL(r.url()).pathname;
			if (EXPECTED_STATUS.some(([re, s]) => re.test(path) && s === r.status())) return;
			problems.push(`[${step}] HTTP ${r.status()} ${r.request().method()} ${path}`);
		});
	};
	ctx.on('page', attach);
}

async function context(browser: Browser, signedIn = true) {
	const ctx = await newE2EContext(browser, VIEWPORT);
	await watch(ctx);
	await ctx.addInitScript(() => {
		if (location.origin !== 'null' && !localStorage.getItem('sameframe.theme'))
			localStorage.setItem('sameframe.theme', 'dark');
	});
	if (signedIn) await login(ctx.request, env.adminUser, env.adminPass);
	return ctx;
}

/* ---- shared state ---------------------------------------------------------------------- */

let ctx: BrowserContext;
let page: Page;
let roomId: string;
let libraryName: string;

test.beforeAll(async ({ browser }) => {
	ctx = await context(browser);
	libraryName = (await uploadLibraryFile(ctx.request, path.join(env.mediaDir, 'long.mp4'))).name;
	await ctx.clearCookies();
	page = await ctx.newPage();
});

test.afterAll(async () => {
	await ctx?.close();
	console.log(`[walk] CSP violations: ${csp.length}, other problems: ${problems.length}`);
	for (const v of [...csp, ...problems]) console.log(`  ${v}`);
});

test.afterEach(() => {
	expect(csp, 'CSP violations').toEqual([]);
	expect(problems, 'unexpected errors').toEqual([]);
});

/* ---- helpers ----------------------------------------------------------------------------- */

async function room() {
	return page.evaluate(() => {
		type R = {
			sync: { state: string };
			playback: { playing: boolean; media: { source: string; title: string } | null };
		};
		const r = (window as unknown as { __sameframeRoom?: R }).__sameframeRoom;
		return {
			state: r?.sync.state ?? null,
			playing: r?.playback.playing ?? false,
			source: r?.playback.media?.source ?? null
		};
	});
}

async function addUrl(url: string) {
	const bar = page.locator('.a-info');
	await bar.getByLabel('Media link').fill(url);
	await bar.getByTestId('add-preview').getByRole('button', { name: 'Play now' }).click();
	await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur?.());
}

/** Waits until the <video> element runs past `min` seconds of `src`. */
async function videoPlays(srcPart: string, min = 1.5) {
	await expect
		.poll(
			async () => {
				const p = await probe(page);
				return !p.paused && p.t > min && p.src.includes(srcPart);
			},
			{ timeout: 30_000, intervals: [500] }
		)
		.toBe(true);
}

/* ---- the walk ------------------------------------------------------------------------------ */

test('login page, sign in through the form', async () => {
	step = 'login';
	await page.goto('/login');
	// Production: the CSP header is there (the dev server has none).
	const policy = (await page.request.get('/login')).headers()['content-security-policy'];
	console.log(`[walk] CSP: ${policy ?? '(none)'}`);
	if (policy) {
		// Canary: a frame from a host outside frame-src must be reported, or the detector is broken.
		await page.evaluate(() => {
			const f = document.createElement('iframe');
			f.src = 'https://example.com/';
			document.body.append(f);
			setTimeout(() => f.remove(), 500);
		});
		// Both channels: the securitypolicyviolation event and the console's "Refused to frame".
		await expect.poll(() => csp.filter((v) => v.includes('frame')).length).toBe(2);
		await page.waitForTimeout(600);
		csp.length = 0;
	}
	await page.getByLabel('Username').fill(env.adminUser);
	await page.getByLabel('Password', { exact: true }).fill(env.adminPass);
	await page.getByRole('button', { name: 'Sign in' }).click();
	await page.waitForURL((u) => u.pathname === '/');
	step = 'dashboard';
	await expect(page.getByRole('button', { name: 'New room' }).first()).toBeVisible();
});

test('invite page (signed out) and account creation', async ({ browser }) => {
	step = 'invite';
	const { invite } = await api.post<{ invite: { code: string } }>(
		ctx.request,
		'/api/admin/invites',
		{ maxUses: 1 }
	);
	const guest = await context(browser, false);
	const p = await guest.newPage();
	await p.goto(`/invite/${invite.code}`);
	await p.getByLabel('Username').fill(`walk${Date.now() % 100000}`);
	await p.getByLabel('Display name').fill('Walker');
	await p.getByLabel('Password', { exact: true }).fill('walk-password-1');
	await p.getByRole('button', { name: 'Create account' }).click();
	await p.waitForURL((u) => u.pathname === '/');
	await expect(p.getByRole('heading').first()).toBeVisible();
	await guest.close();
});

test('dashboard: new-room modal creates a room', async () => {
	step = 'new-room';
	await page.goto('/');
	await page.getByRole('button', { name: 'New room' }).first().click();
	const dialog = page.getByRole('dialog');
	await dialog.getByLabel('Name').fill('Walk room');
	await dialog.getByRole('button', { name: 'Create room' }).click();
	await page.waitForURL(/\/room\//);
	roomId = page.url().split('/room/')[1];
	step = 'room-idle';
	await expect(page.getByTestId('room')).toBeVisible({ timeout: 20_000 });
	await expect(page.getByTestId('sync-pill').first()).toBeVisible();
});

test('room: library file', async () => {
	step = 'room-library';
	await page.locator('.a-info').getByRole('button', { name: 'Library' }).click();
	const picker = page.getByTestId('library-picker');
	await picker
		.getByRole('button', { name: new RegExp(libraryName.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')) })
		.click();
	await page.getByRole('dialog').getByRole('button', { name: 'Play now' }).click();
	await videoPlays('/api/files/');
});

test('room: direct MP4 link', async () => {
	step = 'room-mp4';
	await addUrl(`${env.media}/short.mp4`);
	await videoPlays('short.mp4');
});

test('room: HLS, native (local stream)', async () => {
	step = 'room-hls-native';
	await addUrl(`${env.media}/hls/index.m3u8`);
	await expect.poll(async () => (await room()).source, { timeout: 15_000 }).toBe('hls');
	await videoPlays('', 2);
	console.log(`[walk] HLS (native) video src: ${(await probe(page)).src.slice(0, 50)}`);
});

test('room: HLS via hls.js (local stream)', async () => {
	step = 'room-hls-js';
	// hls.js's ESM build transmuxes on the main thread (no inline worker without
	// `workerPath`), so a worker is logged, not required.
	const workers: string[] = [];
	page.on('worker', (w) => workers.push(w.url()));
	await page.evaluate(() => sessionStorage.setItem('e2e.hlsjs', '1'));
	await page.reload();
	await expect(page.getByTestId('room')).toBeVisible({ timeout: 20_000 });
	await videoPlays('blob:', 2);
	console.log(`[walk] hls.js (MSE blob: source), workers: [${workers.join(', ')}]`);
});

test('room: HLS via hls.js (public https stream)', async () => {
	test.skip(!LIVE, 'set E2E_LIVE=1');
	step = 'room-hls-live';
	await addUrl(HLS_LIVE);
	await expect.poll(async () => (await room()).source, { timeout: 15_000 }).toBe('hls');
	await videoPlays('blob:', 2);
});

test('room: YouTube embed', async () => {
	test.skip(!LIVE, 'set E2E_LIVE=1');
	step = 'room-youtube';
	await addUrl(YT);
	await expect(page.getByTestId('youtube').locator('iframe')).toBeAttached({ timeout: 20_000 });
	await expect.poll(async () => (await room()).state, { timeout: 40_000 }).toBe('in-sync');
	await page.waitForTimeout(3000);
});

test('room: audio file', async () => {
	step = 'room-audio';
	await addUrl(`${env.media}/tone.mp3`);
	await videoPlays('tone.mp3');
});

test('room: tabs and deep-link reload (SPA fallback)', async () => {
	step = 'room-tabs';
	for (const tab of [/Queue/, /People/, /Chat/]) {
		await page.getByRole('tab', { name: tab }).click();
	}
	await page.locator('.a-side').getByLabel('Message', { exact: true }).fill('hello from the walk');
	await page.locator('.a-side').getByLabel('Message', { exact: true }).press('Enter');
	await expect(page.getByTestId('chat-message').last()).toContainText('hello from the walk');
	await page.getByRole('button', { name: 'Room settings' }).first().click();
	await expect(page.getByTestId('settings-panel')).toBeVisible();
	step = 'room-reload';
	await page.goto(`/room/${roomId}`);
	await page.reload();
	await expect(page.getByTestId('room')).toBeVisible({ timeout: 20_000 });
	await videoPlays('tone.mp3');
});

test('library: grid, list, preview, folder, upload through the UI', async () => {
	step = 'library-grid';
	await page.evaluate(() => localStorage.setItem('sameframe.library.view', JSON.stringify('grid')));
	await page.goto('/library');
	await expect(page.getByRole('button', { name: libraryName, exact: true }).first()).toBeVisible();
	step = 'library-preview';
	await page.getByRole('button', { name: libraryName, exact: true }).first().click();
	await page.waitForFunction(
		() => (document.querySelector<HTMLVideoElement>('[role=dialog] video')?.readyState ?? 0) >= 2,
		null,
		{ timeout: 15_000 }
	);
	await page.keyboard.press('Escape');
	step = 'library-list';
	await page.evaluate(() => localStorage.setItem('sameframe.library.view', JSON.stringify('list')));
	await page.reload();
	await expect(page.locator('table')).toBeVisible();
	step = 'library-folder';
	const folder = `Walk ${Date.now() % 100000}`;
	await page.getByRole('button', { name: 'New folder' }).first().click();
	await page.getByRole('dialog').getByLabel('Name').fill(folder);
	await page.getByRole('button', { name: 'Create folder' }).click();
	await page.getByRole('link', { name: folder }).click();
	await page.waitForURL(/\/library\/.+/);
	step = 'library-upload';
	await page
		.locator('input[type=file][multiple]')
		.setInputFiles([path.join(env.mediaDir, 'short.mp4')]);
	await page
		.getByRole('region', { name: 'Uploads' })
		.getByText(/1 upload complete/)
		.waitFor({ timeout: 60_000 });
	const folderId = page.url().split('/library/')[1];
	await expect
		.poll(
			async () => {
				const l = await api.get<{ files: { name: string; status: string }[] }>(
					ctx.request,
					`/api/library?folder=${folderId}`
				);
				return l.files.find((f) => f.name === 'short.mp4')?.status;
			},
			{ timeout: 60_000, intervals: [1000] }
		)
		.toBe('ready');
	await expect(page.locator('table').getByText('Processing…')).toHaveCount(0);
	step = 'library-reload';
	await page.reload();
	await expect(page.locator('table').getByText('short.mp4')).toBeVisible();
});

test('downloads page', async () => {
	step = 'downloads';
	await page.goto('/downloads');
	await page.getByRole('textbox', { name: 'Video link' }).fill(`${env.media}/short.mp4`);
	await page.waitForTimeout(1500);
});

test('admin: users, invites, system', async () => {
	step = 'admin-users';
	await page.goto('/admin');
	await page.getByRole('button', { name: 'New user' }).click();
	await expect(page.getByRole('dialog')).toBeVisible();
	await page.keyboard.press('Escape');
	for (const tab of ['Invites', 'System', 'Users']) {
		step = `admin-${tab.toLowerCase()}`;
		await page.getByRole('tab', { name: tab }).click();
		await page.waitForTimeout(500);
	}
	step = 'admin-invite';
	await page.getByRole('tab', { name: 'Invites' }).click();
	await page.getByRole('button', { name: 'New invite' }).click();
	await page.getByRole('button', { name: 'Create invite' }).click();
	await page.getByText('Invite link').first().waitFor();
	await page.keyboard.press('Escape');
});

test('settings and theme switch', async () => {
	step = 'settings';
	await page.goto('/settings');
	const html = page.locator('html');
	await page.getByRole('radio', { name: 'Light' }).click();
	await expect(html).toHaveAttribute('data-theme', 'light');
	step = 'settings-light-reload';
	await page.reload();
	await expect(html).toHaveAttribute('data-theme', 'light');
	await page.getByRole('radio', { name: 'Dark' }).click();
	await expect(html).toHaveAttribute('data-theme', 'dark');
	step = 'not-found';
	await page.goto('/does/not/exist');
	await expect(page.getByRole('heading').first()).toBeVisible();
});

test('sign out', async () => {
	step = 'logout';
	await page.goto('/');
	await page.getByRole('button', { name: 'Account menu' }).click();
	await page.getByRole('menuitem', { name: /Sign out/ }).click();
	await page.waitForURL(/\/login/);
	step = 'end';
});
