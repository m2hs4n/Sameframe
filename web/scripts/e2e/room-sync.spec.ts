/**
 * Two real browsers in one room: proves synchronised playback, permissions, reconnects,
 * the queue, chat and moderation against a live backend.
 *
 * Needs: the backend + Vite dev server (`E2E_BASE_URL`, default http://localhost:5174), and a
 * static media server with Range support (`E2E_MEDIA_URL`) serving long.mp4 (≥ 90 s video),
 * short.mp4 (≈ 8 s video) and tone.mp3, whose files also live in `E2E_MEDIA_DIR` (long.mp4 is
 * uploaded to the library). Accounts: `E2E_ADMIN_USER` / `E2E_ADMIN_PASSWORD` (room owner,
 * default admin / changeme123); the regular user `E2E_USER` / `E2E_USER_PASSWORD` is created
 * when missing.
 *
 *   npm run test:e2e
 */
import path from 'node:path';
import { expect, test, type Browser, type BrowserContext, type Page } from '@playwright/test';
import {
	blur,
	createRoom,
	ensureUser,
	env,
	login,
	newE2EContext,
	onlyInMode,
	probe,
	probeBoth,
	uploadLibraryFile
} from './helpers';

test.describe.configure({ mode: 'serial' });
onlyInMode('private');

const VIEWPORT = { width: 1280, height: 800 };
const drifts: number[] = [];

let ctxA: BrowserContext;
let ctxB: BrowserContext;
let a: Page;
let b: Page;
let roomId: string;
let libraryName: string;
const wsList: import('@playwright/test').WebSocket[] = [];

async function newUserContext(browser: Browser, user: string, pass: string) {
	const ctx = await newE2EContext(browser, VIEWPORT);
	await login(ctx.request, user, pass);
	return ctx;
}

async function openRoom(page: Page) {
	await page.goto(`/room/${roomId}`);
	await expect(page.getByTestId('room')).toBeVisible({ timeout: 20_000 });
}

/** Adds a URL through the desktop add-bar. */
async function addUrl(page: Page, url: string, action: 'Play now' | 'Add to queue') {
	const bar = page.locator('.a-info');
	await bar.getByLabel('Media link').fill(url);
	const preview = bar.getByTestId('add-preview');
	await expect(preview).toBeVisible();
	await preview.getByRole('button', { name: action }).click();
	await blur(page);
}

/** Waits until both players run the same media and returns a same-instant sample. */
async function settled(mediaId?: string) {
	await expect
		.poll(
			async () => {
				const s = await probeBoth(a, b);
				return (
					!s.a.paused &&
					!s.b.paused &&
					s.a.mediaId !== null &&
					s.a.mediaId === s.b.mediaId &&
					(!mediaId || s.a.mediaId === mediaId) &&
					s.diff < 0.3
				);
			},
			{ timeout: 15_000, intervals: [250] }
		)
		.toBe(true);
}

/** Samples drift several times; asserts the bounds and records the numbers. */
async function assertInSync(label: string, samples = 5) {
	for (let i = 0; i < samples; i++) {
		const s = await probeBoth(a, b);
		drifts.push(s.diff);
		expect(s.diff, `${label}: A/B drift`).toBeLessThan(0.3);
		expect(Math.abs(s.a.t - (s.a.target ?? 0)), `${label}: A vs room target`).toBeLessThan(0.5);
		expect(Math.abs(s.b.t - (s.b.target ?? 0)), `${label}: B vs room target`).toBeLessThan(0.5);
		await a.waitForTimeout(400);
	}
}

const mediaId = (p: Page) => probe(p).then((x) => x.mediaId);

test.beforeAll(async ({ browser }) => {
	ctxA = await newUserContext(browser, env.adminUser, env.adminPass);
	await ensureUser(ctxA.request);
	ctxB = await newUserContext(browser, env.userName, env.userPass);
	roomId = await createRoom(ctxA.request, `E2E sync ${new Date().toISOString().slice(11, 19)}`);
	if (env.mediaDir) {
		const f = await uploadLibraryFile(ctxA.request, path.join(env.mediaDir, 'long.mp4'));
		libraryName = f.name;
	}
	a = await ctxA.newPage();
	a.on('websocket', (ws) => wsList.push(ws));
	b = await ctxB.newPage();
	await openRoom(a);
	await openRoom(b);
});

test.afterAll(async () => {
	const sorted = [...drifts].sort((x, y) => x - y);
	if (sorted.length) {
		const median = sorted[Math.floor(sorted.length / 2)];
		console.log(
			`[sync] samples=${sorted.length} median=${(median * 1000).toFixed(0)}ms ` +
				`p90=${(sorted[Math.floor(sorted.length * 0.9)] * 1000).toFixed(0)}ms ` +
				`worst=${(sorted.at(-1)! * 1000).toFixed(0)}ms`
		);
	}
	await ctxA?.close();
	await ctxB?.close();
});

test('1. a direct video starts on both and stays in sync', async () => {
	await addUrl(a, `${env.media}/long.mp4`, 'Play now');
	await settled();
	await a.waitForTimeout(5000);
	await assertInSync('direct video');
	// The control bar follows playback (time display and seek bar).
	await b.getByTestId('player').hover();
	const seek = b.getByRole('slider', { name: 'Seek' });
	await expect(seek).not.toHaveAttribute('aria-valuetext', /^0:0[0-3] of/);
	const v1 = Number(await seek.getAttribute('aria-valuenow'));
	await b.waitForTimeout(1200);
	expect(Number(await seek.getAttribute('aria-valuenow'))).toBeGreaterThan(v1);
});

test('1b. a library file (cookie-authenticated Range streaming) plays in sync', async () => {
	test.skip(!env.mediaDir, 'E2E_MEDIA_DIR not set');
	const before = await mediaId(a);
	await a.locator('.a-info').getByRole('button', { name: 'Library' }).click();
	const picker = a.getByTestId('library-picker');
	await expect(picker).toBeVisible();
	await picker
		.getByRole('button', { name: new RegExp(libraryName.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')) })
		.click();
	await a.getByRole('dialog').getByRole('button', { name: 'Play now' }).click();
	await expect.poll(() => mediaId(b)).not.toBe(before);
	await settled();
	expect((await probe(b)).src).toContain('/api/files/');
	await a.waitForTimeout(3000);
	await assertInSync('library file');
});

test('1c. unmuting after turning the volume down to 0 makes sound again', async () => {
	await blur(b);
	const element = () =>
		b.evaluate(() => {
			const v = document.querySelector<HTMLVideoElement>('[data-testid="video"]')!;
			return { volume: v.volume, muted: v.muted };
		});
	for (let i = 0; i < 10; i++) await b.keyboard.press('ArrowDown');
	await expect.poll(element).toEqual({ volume: 0, muted: true });
	await b.keyboard.press('m');
	await expect.poll(element).toEqual({ volume: 1, muted: false });
	// Muting and unmuting restarts B's audio output, which nudges its clock by ~0.1 s for a
	// moment; let the sync engine pull it back before the next test measures tight drift.
	await expect
		.poll(async () => (await probeBoth(a, b)).diff, { timeout: 10_000, intervals: [250] })
		.toBeLessThan(0.05);
});

test('2. pause, seek and play propagate both ways', async () => {
	await blur(a);
	await a.keyboard.press('k');
	await expect
		.poll(async () => (await probe(b)).paused, { timeout: 1000, intervals: [100] })
		.toBe(true);
	await b.waitForTimeout(400);
	let s = await probeBoth(a, b);
	expect(s.a.paused).toBe(true);
	expect(s.diff, 'paused at the same position').toBeLessThanOrEqual(0.1);

	// A seeks forward 10 s while paused → B follows.
	const from = s.a.t;
	await a.keyboard.press('l');
	await expect
		.poll(async () => (await probe(b)).t, { timeout: 2000, intervals: [100] })
		.toBeGreaterThan(from + 9);
	await b.waitForTimeout(300);
	s = await probeBoth(a, b);
	expect(s.diff).toBeLessThanOrEqual(0.3);

	// B (with control) plays → A plays.
	await blur(b);
	await b.keyboard.press('k');
	await expect
		.poll(async () => (await probe(a)).paused, { timeout: 1500, intervals: [100] })
		.toBe(false);
	await settled();
	await a.waitForTimeout(1500);
	await assertInSync('after B played', 3);
});

test('2a. clicking on the picture does not change the room state (both stay playing)', async () => {
	await settled();
	const shield = a.getByTestId('player-shield');
	const bar = a.getByTestId('player-controls');
	// A single click only toggles the controls; a second click a moment later toggles them back.
	await shield.click({ position: { x: 300, y: 150 } });
	await a.waitForTimeout(600);
	const shownAfterOne = await bar.getAttribute('data-visible');
	await shield.click({ position: { x: 300, y: 150 } });
	await a.waitForTimeout(600);
	expect(await bar.getAttribute('data-visible')).not.toBe(shownAfterOne);
	// Also clicks on B's picture, and a real mouse click in the middle of A's video.
	await b.getByTestId('player-shield').click();
	const box = (await a.getByTestId('player').boundingBox())!;
	await a.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
	await a.waitForTimeout(1200);
	const s = await probeBoth(a, b);
	expect(s.a.playing && s.b.playing, 'room still playing').toBe(true);
	expect(s.a.paused || s.b.paused, 'no element paused').toBe(false);
	expect(s.diff).toBeLessThan(0.3);
});

test('2b. the centre play button resumes for both', async () => {
	await blur(a);
	await a.keyboard.press('k');
	await expect
		.poll(async () => (await probe(b)).paused, { timeout: 1500, intervals: [100] })
		.toBe(true);
	// Paused: A (control) sees the centre button; it is the only target on the picture.
	const centre = a.getByTestId('centre-play');
	await expect(centre).toBeVisible();
	await expect(a.getByTestId('player-controls')).toHaveAttribute('data-visible', 'true');
	await centre.click();
	await expect
		.poll(async () => (await probe(b)).paused, { timeout: 1500, intervals: [100] })
		.toBe(false);
	await expect(centre).toBeHidden();
	await settled();
	await a.waitForTimeout(1000);
	await assertInSync('after centre play', 3);
});

test('2c. three quick seek presses all apply on both browsers', async () => {
	await blur(a);
	await a.waitForTimeout(500);
	const frames: string[] = [];
	{
		for (const ws of wsList) {
			ws.on('framesent', (f) => frames.push(`> ${String(f.payload)}`));
			ws.on(
				'framereceived',
				(f) =>
					!String(f.payload).includes('pong') && frames.push(`< ${String(f.payload).slice(0, 220)}`)
			);
		}
	}
	const start = (await probe(a)).t;
	await a.keyboard.press('l');
	await a.keyboard.press('l');
	await a.keyboard.press('l');
	await a.waitForTimeout(2500);
	const s = await probeBoth(a, b);
	if (s.a.t - start <= 30 || process.env.E2E_TRACE) {
		console.log(frames.filter((f) => !f.includes('"ping"') && !f.includes('status')).join('\n'));
	}
	// 3 × 10 s plus ~2.5 s of playback.
	expect(s.a.t - start, 'A advanced by three steps').toBeGreaterThan(30);
	expect(s.a.t - start).toBeLessThan(35);
	expect(s.diff).toBeLessThan(0.3);
	// Back to the start of the clip so later steps have room to play.
	await a.keyboard.press('j');
	await a.keyboard.press('j');
	await a.keyboard.press('j');
	await settled();
});

test('3. revoking control locks B; restoring it works again', async () => {
	await a.getByRole('tab', { name: /People/ }).click();
	const glyph = a.getByRole('button', { name: 'Player control for Bea' });
	await expect(glyph).toHaveAttribute('aria-pressed', 'true');
	await glyph.click();
	await expect(glyph).toHaveAttribute('aria-pressed', 'false');

	// B's transport controls are locked.
	await b.getByTestId('player').hover();
	const playBtn = b
		.getByRole('group', { name: 'Player controls' })
		.getByRole('button', { name: /^(Play|Pause)$/ });
	await expect(playBtn).toHaveAttribute('aria-disabled', 'true');

	// B's attempt changes nothing for A (keys, and a click on the picture).
	await blur(b);
	await b.keyboard.press('k');
	await b.keyboard.press('l');
	await b.getByTestId('player-shield').click();
	await a.waitForTimeout(1500);
	const s = await probeBoth(a, b);
	expect(s.a.paused, 'A still playing').toBe(false);
	expect(s.b.paused, 'B snapped back to playing').toBe(false);
	expect(s.diff).toBeLessThan(0.3);

	// Paused by A: B (no control) gets the quiet "Paused" label instead of the centre button.
	await blur(a);
	await a.keyboard.press('k');
	await expect(b.getByTestId('paused-label')).toBeVisible({ timeout: 2000 });
	await expect(b.getByTestId('centre-play')).toHaveCount(0);
	await a.keyboard.press('k');
	await settled();

	await glyph.click();
	await expect(glyph).toHaveAttribute('aria-pressed', 'true');
	await expect(playBtn).not.toHaveAttribute('aria-disabled', 'true');
	await b.keyboard.press('k');
	await expect
		.poll(async () => (await probe(a)).paused, { timeout: 1500, intervals: [100] })
		.toBe(true);
	await b.keyboard.press('k');
	await settled();
	await a.getByRole('tab', { name: /Chat/ }).click();
});

test('4. B reloads mid-playback and is back in sync within 3 s', async () => {
	await b.reload();
	const t0 = Date.now();
	await expect(b.getByTestId('room')).toBeVisible();
	await expect
		.poll(
			async () => {
				const s = await probeBoth(a, b);
				return !s.b.paused && s.diff < 0.3;
			},
			{ timeout: 3000, intervals: [100] }
		)
		.toBe(true);
	console.log(`[sync] reload → in sync after ${Date.now() - t0} ms`);
	if (process.env.E2E_TRACE) {
		for (let i = 0; i < 25; i++) {
			const x = await probeBoth(a, b);
			console.log(
				`[trace] +${Date.now() - t0}ms a-b=${((x.a.t - x.b.t) * 1000).toFixed(0)}ms b-target=${((x.b.t - (x.b.target ?? 0)) * 1000).toFixed(0)}ms rate=${x.b.rate.toFixed(3)}`
			);
			await a.waitForTimeout(200);
		}
	}
	await a.waitForTimeout(1000);
	await assertInSync('after reload', 3);
});

test('5. a stalled viewer catches up by itself and never disturbs the room', async () => {
	// Behind the engine's back: pause B's element and rewind it 4 s.
	await b.evaluate(() => {
		const v = document.querySelector<HTMLVideoElement>('[data-testid="video"]')!;
		v.pause();
		v.currentTime = Math.max(0, v.currentTime - 4);
	});
	await expect
		.poll(async () => (await probeBoth(a, b)).diff, { timeout: 4000, intervals: [200] })
		.toBeLessThan(0.3);

	// Network stall: throttle B hard for a few seconds while A keeps going.
	const cdp = await ctxB.newCDPSession(b);
	await cdp.send('Network.enable');
	await cdp.send('Network.emulateNetworkConditions', {
		offline: false,
		latency: 400,
		downloadThroughput: 40 * 1024,
		uploadThroughput: 40 * 1024
	});
	const aStart = await probe(a);
	await a.waitForTimeout(4000);
	const aEnd = await probe(a);
	expect(aEnd.paused, 'A never paused').toBe(false);
	expect(aEnd.t - aStart.t, 'A kept playing in real time').toBeGreaterThan(3.5);
	await cdp.send('Network.emulateNetworkConditions', {
		offline: false,
		latency: 0,
		downloadThroughput: -1,
		uploadThroughput: -1
	});
	await expect
		.poll(async () => (await probeBoth(a, b)).diff, { timeout: 10_000, intervals: [250] })
		.toBeLessThan(0.3);
	await cdp.detach();
	await assertInSync('after stall', 3);
});

test('6. queue: add, reorder, remove, auto-advance, skip', async () => {
	await addUrl(a, `${env.media}/short.mp4?q=1`, 'Play now');
	await expect.poll(() => probe(b).then((x) => x.src)).toContain('short.mp4');
	await addUrl(a, `${env.media}/tone.mp3`, 'Add to queue');
	await addUrl(a, `${env.media}/long.mp4?q=2`, 'Add to queue');
	await addUrl(a, `${env.media}/long.mp4?q=3`, 'Add to queue');

	await a.getByRole('tab', { name: /Queue/ }).click();
	await b.getByRole('tab', { name: /Queue/ }).click();
	const titlesB = () =>
		b.getByTestId('queue-item').locator('p.truncate.font-medium').allInnerTexts();
	await expect.poll(() => b.getByTestId('queue-item').count()).toBe(3);

	// Reorder: second long → top (keyboard on the drag handle).
	const itemsA = a.getByTestId('queue-item');
	await itemsA
		.nth(1)
		.getByRole('button', { name: /Reorder/ })
		.focus();
	await a.keyboard.press('ArrowUp');
	await expect.poll(titlesB).toEqual(['long', 'tone', 'long']);

	// Remove the last one through its menu.
	await itemsA
		.nth(2)
		.getByRole('button', { name: /Options for/ })
		.click();
	await a.getByRole('menuitem', { name: 'Remove' }).click();
	await expect.poll(() => b.getByTestId('queue-item').count()).toBe(2);

	// Auto-advance at the end of the short clip → long plays on both.
	await expect
		.poll(() => probe(b).then((x) => x.src), { timeout: 20_000 })
		.toContain('long.mp4?q=2');
	await settled();
	await expect.poll(() => b.getByTestId('queue-item').count()).toBe(1);
	await a.waitForTimeout(2000);
	await assertInSync('after auto-advance', 3);

	// Skip → the audio file plays on both.
	await a.getByTestId('queue-panel').getByRole('button', { name: 'Skip' }).click();
	await expect.poll(() => probe(b).then((x) => x.src)).toContain('tone.mp3');
	await settled();
	await a.waitForTimeout(2000);
	await assertInSync('audio', 3);
	await expect(b.getByTestId('queue-panel').getByText('Queue is empty.')).toBeVisible();
	await a.getByRole('tab', { name: /Chat/ }).click();
	await b.getByRole('tab', { name: /Chat/ }).click();
});

test('7. chat round-trip; kick and ban', async () => {
	const text = `hello from A ${Date.now()}`;
	await a.locator('.a-side').getByLabel('Message', { exact: true }).fill(text);
	await a.locator('.a-side').getByLabel('Message', { exact: true }).press('Enter');
	await expect(b.getByTestId('chat-message').filter({ hasText: text })).toBeVisible();
	await b.locator('.a-side').getByLabel('Message', { exact: true }).fill('hi A');
	await b.locator('.a-side').getByLabel('Message', { exact: true }).press('Enter');
	await expect(a.getByTestId('chat-message').filter({ hasText: 'hi A' })).toBeVisible();

	// Kick → removed state, no reconnect.
	await a.getByRole('tab', { name: /People/ }).click();
	const row = a.getByTestId('member-row').filter({ hasText: 'Bea' });
	await row.getByRole('button', { name: 'Actions for Bea' }).click();
	await a.getByRole('menuitem', { name: 'Kick' }).click();
	await expect(b.getByTestId('room-gone')).toHaveAttribute('data-reason', 'kick');
	await b.waitForTimeout(3000);
	await expect(b.getByTestId('room-gone')).toBeVisible();
	await expect(a.getByTestId('member-row').filter({ hasText: 'Bea' })).toHaveCount(0);

	// Rejoin works after a kick.
	await b.getByRole('button', { name: 'Rejoin' }).click();
	await expect(b.getByTestId('room')).toBeVisible();
	await expect(a.getByTestId('member-row').filter({ hasText: 'Bea' })).toHaveCount(1);

	// Ban → banned state; a reload cannot rejoin.
	await a
		.getByTestId('member-row')
		.filter({ hasText: 'Bea' })
		.getByRole('button', { name: 'Actions for Bea' })
		.click();
	await a.getByRole('menuitem', { name: /^Ban/ }).click();
	await a.getByRole('dialog').getByRole('button', { name: 'Ban' }).click();
	await expect(b.getByTestId('room-gone')).toHaveAttribute('data-reason', 'ban');
	await b.reload();
	await expect(b.getByTestId('room-gone')).toHaveAttribute('data-reason', 'ban', {
		timeout: 15_000
	});

	// Unban from the Banned section.
	await a.getByRole('button', { name: /Banned/ }).click();
	await a.getByTestId('ban-list').getByRole('button', { name: 'Unban' }).click();
	await b.reload();
	await expect(b.getByTestId('room')).toBeVisible({ timeout: 15_000 });
});

/**
 * The menu (or popover) is on top where it is: the topmost element at the centre of each of
 * its items is part of it — not the player covering it.
 */
async function onTop(page: Page, selector: string) {
	return page.evaluate((selector) => {
		const panel = document.querySelector(selector);
		if (!panel) return 'missing';
		const r = panel.getBoundingClientRect();
		if (r.width === 0 || r.height === 0) return 'empty';
		const hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
		if (!hit || !panel.contains(hit)) return `covered by ${hit?.tagName ?? 'nothing'}`;
		const fs = document.fullscreenElement;
		if (fs && !fs.contains(panel)) return 'outside the fullscreen element';
		return 'ok';
	}, selector);
}

/**
 * Brings the control bar up: pointer moves over the player. Two points apart, since a move
 * near where the bar last hid is ignored on purpose.
 */
async function showControls(page: Page) {
	const player = page.getByTestId('player');
	await player.hover({ position: { x: 40, y: 40 } });
	await player.hover({ position: { x: 120, y: 90 } });
	await expect(page.getByTestId('player-controls')).toHaveAttribute('data-visible', 'true');
}

/** Opens the speed menu from the player's control bar and picks `label`. */
async function pickRate(page: Page, label: string, expectRate: number) {
	const player = page.getByTestId('player');
	await showControls(page);
	await player.getByRole('button', { name: /^Playback speed/ }).click();
	const menu = page.getByRole('menu');
	await expect(menu).toBeVisible();
	expect(await onTop(page, '[role="menu"]')).toBe('ok');
	await menu.getByRole('menuitem', { name: label }).click();
	await expect(menu).toHaveCount(0);
	await expect.poll(async () => (await probe(page)).rate).toBe(expectRate);
}

test('8. the speed menu and the reaction picker open above the player in full screen', async ({
	browser
}) => {
	// The CSS "fill the window" fallback (iPhone Safari): no Fullscreen API.
	const ctx = await newE2EContext(browser, VIEWPORT);
	await ctx.addInitScript(() => {
		Object.defineProperty(Document.prototype, 'fullscreenEnabled', { get: () => false });
	});
	await login(ctx.request, env.adminUser, env.adminPass);
	const p = await ctx.newPage();
	await openRoom(p);
	await p.evaluate(
		(url) =>
			(
				window as unknown as { __sameframeRoom: { addUrl(u: string, m: string): boolean } }
			).__sameframeRoom.addUrl(url, 'now'),
		`${env.media}/long.mp4`
	);
	await expect.poll(async () => (await probe(p)).paused).toBe(false);
	const player = p.getByTestId('player');
	await showControls(p);
	await player.getByRole('button', { name: 'Full screen' }).click();
	await expect(player).toHaveAttribute('data-fill', 'true');
	await pickRate(p, '1.5×', 1.5);
	// The reaction picker of the control bar (rendered in place), too.
	await showControls(p);
	await player.getByTestId('react-button').click();
	await expect(p.getByTestId('reaction-row')).toBeVisible();
	expect(await onTop(p, '[data-testid="reaction-row"]')).toBe('ok');
	await player.getByTestId('react-button').click();
	await expect(p.getByTestId('reaction-row')).toHaveCount(0);
	// Esc closes the speed menu first; the next one leaves the fill mode.
	await showControls(p);
	await player.getByRole('button', { name: /^Playback speed/ }).click();
	await expect(p.getByRole('menu')).toBeVisible();
	await p.keyboard.press('Escape');
	await expect(p.getByRole('menu')).toHaveCount(0);
	await expect(player).toHaveAttribute('data-fill', 'true');
	await p.keyboard.press('Escape');
	await expect(player).not.toHaveAttribute('data-fill', 'true');
	await ctx.close();

	// Real fullscreen (Fullscreen API): only the player box is shown.
	const fsPlayer = a.getByTestId('player');
	await showControls(a);
	await fsPlayer.getByRole('button', { name: 'Full screen' }).click();
	await expect.poll(() => a.evaluate(() => !!document.fullscreenElement)).toBe(true);
	await pickRate(a, 'Normal', 1);
	await a.evaluate(() => document.exitFullscreen());
	await expect.poll(() => a.evaluate(() => !!document.fullscreenElement)).toBe(false);
});
