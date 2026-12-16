/**
 * Live third-party sources (needs internet): YouTube embed and a public HLS stream, two
 * viewers. Opt-in: `E2E_LIVE=1 npm run test:e2e -- room-sources`.
 */
import { expect, test, type BrowserContext, type Page } from '@playwright/test';
import { blur, createRoom, ensureUser, env, login, newE2EContext, probeBoth } from './helpers';

test.describe.configure({ mode: 'serial' });
test.skip(!process.env.E2E_LIVE, 'set E2E_LIVE=1 to test live YouTube / HLS sources');

const YT = process.env.E2E_YOUTUBE_URL ?? 'https://www.youtube.com/watch?v=aqz-KE-bpKQ';
const HLS = process.env.E2E_HLS_URL ?? 'https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8';

let ctxA: BrowserContext;
let ctxB: BrowserContext;
let a: Page;
let b: Page;

type R = { sync: { state: string; drift: number | null }; playback: { playing: boolean } };
const room = (p: Page) =>
	p.evaluate(() => {
		const r = (window as unknown as { __matineeRoom?: R }).__matineeRoom;
		return { state: r?.sync.state, drift: r?.sync.drift ?? null, playing: r?.playback.playing };
	});

async function add(page: Page, url: string) {
	const bar = page.locator('.a-info');
	await bar.getByLabel('Media link').fill(url);
	await bar.getByTestId('add-preview').getByRole('button', { name: 'Play now' }).click();
	await blur(page);
}

test.beforeAll(async ({ browser }) => {
	ctxA = await newE2EContext(browser, { width: 1280, height: 800 });
	await login(ctxA.request, env.adminUser, env.adminPass);
	await ensureUser(ctxA.request);
	ctxB = await newE2EContext(browser, { width: 1280, height: 800 });
	await login(ctxB.request, env.userName, env.userPass);
	const id = await createRoom(ctxA.request, 'E2E live sources');
	a = await ctxA.newPage();
	b = await ctxB.newPage();
	await a.goto(`/room/${id}`);
	await b.goto(`/room/${id}`);
	await expect(a.getByTestId('room')).toBeVisible();
	await expect(b.getByTestId('room')).toBeVisible();
});

test.afterAll(async () => {
	await ctxA?.close();
	await ctxB?.close();
});

test('HLS stream plays in sync (hls.js)', async () => {
	await add(a, HLS);
	await expect
		.poll(
			async () => {
				const s = await probeBoth(a, b);
				return !s.a.paused && !s.b.paused && s.a.t > 1 && s.diff < 0.3;
			},
			{ timeout: 30_000, intervals: [500] }
		)
		.toBe(true);
	await a.waitForTimeout(3000);
	// A remote stream can stall one viewer for a moment while it starts (≈ 0.5 s apart);
	// the sync engine then converges by rate nudging within a few seconds.
	await expect
		.poll(
			async () => {
				const s = await probeBoth(a, b);
				console.log(`[live] hls diff=${(s.diff * 1000).toFixed(0)}ms a=${s.a.t.toFixed(2)}`);
				return s.diff;
			},
			{ timeout: 12_000, intervals: [1000] }
		)
		.toBeLessThan(0.3);
});

test('YouTube embed plays, pauses and resumes on both', async () => {
	await add(a, YT);
	await expect(a.getByTestId('youtube').locator('iframe')).toBeAttached({ timeout: 20_000 });
	await expect(b.getByTestId('youtube').locator('iframe')).toBeAttached({ timeout: 20_000 });
	await expect
		.poll(async () => [(await room(a)).state, (await room(b)).state].join(','), {
			timeout: 40_000,
			intervals: [500]
		})
		.toBe('in-sync,in-sync');
	for (let i = 0; i < 3; i++) {
		const [ra, rb] = await Promise.all([room(a), room(b)]);
		console.log(`[live] youtube drift a=${ra.drift?.toFixed(3)} b=${rb.drift?.toFixed(3)}`);
		await a.waitForTimeout(1000);
	}
	await a.keyboard.press('k');
	await expect(b.getByTestId('youtube-strip')).toContainText('Paused', { timeout: 5000 });
	await a.keyboard.press('k');
	await expect(b.getByTestId('youtube-strip')).toContainText('Playing', { timeout: 5000 });
	await a.screenshot({ path: `${process.env.E2E_OUTPUT_DIR ?? '.'}/youtube-a.png` });
});
