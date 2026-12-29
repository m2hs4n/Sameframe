/**
 * Visual pass over the room at phone / landscape / tablet / desktop sizes in dark and light,
 * against the live backend. Opt-in: `E2E_SHOTS_DIR=/tmp/shots npm run test:e2e -- room-screens`.
 */
import path from 'node:path';
import { expect, test, type BrowserContext, type Page } from '@playwright/test';
import {
	blur,
	createRoom,
	ensureUser,
	env,
	login,
	newE2EContext,
	onlyInMode,
	uploadLibraryFile
} from './helpers';

test.describe.configure({ mode: 'serial' });
onlyInMode('private');
const OUT = process.env.E2E_SHOTS_DIR ?? '';
test.skip(!OUT, 'set E2E_SHOTS_DIR to capture room screenshots');

const VP = {
	phone: { width: 360, height: 740 },
	landscape: { width: 740, height: 360 },
	tablet: { width: 820, height: 1180 },
	desktop: { width: 1440, height: 900 }
} as const;
type Vp = keyof typeof VP;

let ctxA: BrowserContext;
let ctxB: BrowserContext;
let a: Page;
let b: Page;
let roomUrl: string;

async function theme(page: Page, t: 'dark' | 'light') {
	await page.evaluate((t) => {
		localStorage.setItem('sameframe.theme', t);
		document.documentElement.dataset.theme = t;
	}, t);
}

async function shot(page: Page, name: string, vp: Vp, t: 'dark' | 'light' = 'dark') {
	await page.setViewportSize(VP[vp]);
	await theme(page, t);
	await page.waitForTimeout(450);
	await page.screenshot({ path: path.join(OUT, `${name}-${vp}-${t}.png`) });
}

async function add(page: Page, url: string, action: 'Play now' | 'Add to queue') {
	const bar = page.locator('.a-info');
	await bar.getByLabel('Media link').fill(url);
	await bar.getByTestId('add-preview').getByRole('button', { name: action }).click();
	await blur(page);
}

test.beforeAll(async ({ browser }) => {
	ctxA = await newE2EContext(browser, VP.desktop);
	await login(ctxA.request, env.adminUser, env.adminPass);
	await ensureUser(ctxA.request);
	ctxB = await newE2EContext(browser, VP.desktop);
	await login(ctxB.request, env.userName, env.userPass);
	if (env.mediaDir) await uploadLibraryFile(ctxA.request, path.join(env.mediaDir, 'long.mp4'));
	roomUrl = `/room/${await createRoom(ctxA.request, 'Movie night')}`;
	a = await ctxA.newPage();
	b = await ctxB.newPage();
	await a.goto(roomUrl);
	await b.goto(roomUrl);
	await expect(a.getByTestId('room')).toBeVisible();
	await expect(b.getByTestId('room')).toBeVisible();
});

test.afterAll(async () => {
	await ctxA?.close();
	await ctxB?.close();
});

test('room states', async () => {
	await shot(a, 'idle', 'desktop');
	await shot(a, 'idle', 'phone');
	await shot(b, 'idle-viewer', 'desktop', 'light');

	// Chat
	for (const [p, text] of [
		[b, 'Ready when you are 🍿'],
		[a, 'Starting in a sec. Trailer first: https://www.youtube.com/watch?v=aqz-KE-bpKQ'],
		[a, 'then the main feature'],
		[b, 'nice']
	] as const) {
		await p.setViewportSize(VP.desktop);
		await p.locator('.a-side').getByLabel('Message', { exact: true }).fill(text);
		await p.locator('.a-side').getByLabel('Message', { exact: true }).press('Enter');
	}

	// Add-media preview
	await a.setViewportSize(VP.desktop);
	await a.locator('.a-info').getByLabel('Media link').fill(`${env.media}/long.mp4`);
	await expect(a.locator('.a-info').getByTestId('add-preview')).toBeVisible();
	await shot(a, 'add-preview', 'desktop');
	await a
		.locator('.a-info')
		.getByTestId('add-preview')
		.getByRole('button', { name: 'Play now' })
		.click();
	await blur(a);
	await add(a, `${env.media}/tone.mp3`, 'Add to queue');
	await add(a, `${env.media}/short.mp4`, 'Add to queue');
	await add(a, 'https://example.com/some/page', 'Add to queue');
	await a.waitForTimeout(4000);

	// Playing video, all sizes
	await a.getByTestId('player').hover();
	await shot(a, 'playing', 'desktop');
	await shot(a, 'playing', 'desktop', 'light');
	await shot(a, 'playing', 'tablet');
	await shot(a, 'playing', 'phone');
	await shot(a, 'playing', 'phone', 'light');
	await shot(a, 'playing', 'landscape');
	await a.getByRole('button', { name: 'Show chat' }).click();
	await shot(a, 'landscape-chat', 'landscape');
	await a.getByRole('button', { name: 'Hide chat' }).click();

	// Tabs
	await a.setViewportSize(VP.desktop);
	await shot(a, 'tab-chat', 'desktop', 'light');
	await a.getByRole('tab', { name: /Queue/ }).click();
	await shot(a, 'tab-queue', 'desktop');
	await shot(a, 'tab-queue', 'phone');
	await a.getByRole('tab', { name: /People/ }).click();
	await shot(a, 'tab-people', 'desktop');
	await shot(a, 'tab-people', 'phone', 'light');
	await a.setViewportSize(VP.desktop);
	await a.getByRole('button', { name: 'Actions for Bea' }).click();
	await shot(a, 'people-menu', 'desktop');
	await a.keyboard.press('Escape');
	await a.setViewportSize(VP.phone);
	await a.getByRole('button', { name: 'Actions for Bea' }).click();
	await shot(a, 'people-menu', 'phone');
	await a.keyboard.press('Escape');
	await a.setViewportSize(VP.desktop);
	await a.getByRole('button', { name: 'Room settings' }).first().click();
	await shot(a, 'tab-settings', 'desktop');
	await b.getByRole('button', { name: 'Room settings' }).first().click();
	await shot(b, 'tab-settings-viewer', 'desktop');
	await b.getByRole('tab', { name: /Chat/ }).click();

	// Phone: add-media sheet and library picker
	await a.setViewportSize(VP.phone);
	await a.getByRole('button', { name: 'Add media' }).click();
	await a.getByRole('dialog').getByLabel('Media link').fill('https://example.com/some/page');
	await expect(a.getByRole('dialog').getByTestId('add-preview')).toBeVisible();
	await shot(a, 'add-sheet', 'phone');
	await a.getByRole('dialog').getByRole('button', { name: 'Pick from library' }).click();
	await expect(a.getByTestId('library-picker')).toBeVisible();
	await shot(a, 'library-picker', 'phone');
	await a.keyboard.press('Escape');
	await a.setViewportSize(VP.desktop);
	await a.locator('.a-info').getByRole('button', { name: 'Library' }).click();
	await expect(a.getByTestId('library-picker')).toBeVisible();
	await a.getByTestId('library-picker').getByRole('option').first().locator('button').click();
	await shot(a, 'library-picker', 'desktop');
	await a.keyboard.press('Escape');

	// Viewer without control (locked transport)
	await a.getByRole('tab', { name: /People/ }).click();
	await a.getByRole('button', { name: 'Player control for Bea' }).click();
	await b.getByTestId('player').hover();
	await shot(b, 'locked-viewer', 'desktop');
	await a.getByRole('button', { name: 'Player control for Bea' }).click();

	// Audio
	await a.getByRole('tab', { name: /Queue/ }).click();
	await a.getByTestId('queue-panel').getByRole('button', { name: 'Skip' }).click();
	await a.waitForTimeout(3000);
	await shot(a, 'audio', 'desktop');
	await shot(a, 'audio', 'phone', 'light');

	// Kicked
	await a.setViewportSize(VP.desktop);
	await a.getByRole('tab', { name: /People/ }).click();
	await a.getByRole('button', { name: 'Actions for Bea' }).click();
	await a.getByRole('menuitem', { name: 'Kick' }).click();
	await expect(b.getByTestId('room-gone')).toBeVisible();
	await shot(b, 'kicked', 'phone');
	await shot(b, 'kicked', 'desktop', 'light');
});
