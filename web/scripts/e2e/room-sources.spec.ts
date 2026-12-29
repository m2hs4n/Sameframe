/**
 * Live third-party sources (needs internet): YouTube embed (in "Sameframe controls" mode) and a
 * public HLS stream, two viewers. Opt-in: `E2E_LIVE=1 npm run test:e2e -- room-sources`.
 */
import { expect, test, type BrowserContext, type Page } from '@playwright/test';
import {
	blur,
	createRoom,
	ensureUser,
	env,
	login,
	newE2EContext,
	onlyInMode,
	probeBoth
} from './helpers';

test.describe.configure({ mode: 'serial' });
onlyInMode('private');
test.skip(!process.env.E2E_LIVE, 'set E2E_LIVE=1 to test live YouTube / HLS sources');

const YT = process.env.E2E_YOUTUBE_URL ?? 'https://www.youtube.com/watch?v=aqz-KE-bpKQ';
/** A video with an English caption track (the IFrame API's own demo video). */
const YT_CC = process.env.E2E_YOUTUBE_CC_URL ?? 'https://www.youtube.com/watch?v=M7lc1UVf-VE';
const HLS = process.env.E2E_HLS_URL ?? 'https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8';

let ctxA: BrowserContext;
let ctxB: BrowserContext;
let a: Page;
let b: Page;

type R = { sync: { state: string; drift: number | null }; playback: { playing: boolean } };
const room = (p: Page) =>
	p.evaluate(() => {
		const r = (window as unknown as { __sameframeRoom?: R }).__sameframeRoom;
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
	// These tests cover YouTube in "Sameframe controls" mode (shield + Sameframe's bar);
	// room-youtube-native.spec.ts covers YouTube's own controls.
	for (const ctx of [ctxA, ctxB])
		await ctx.addInitScript(() => {
			try {
				localStorage.setItem('sameframe.youtube.mode', 'sameframe');
			} catch {
				/* storage unavailable */
			}
		});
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

/** The YouTube embed's own <video> (Playwright can reach into the cross-origin frame). */
async function ytVideo(p: Page) {
	const frame = p.frames().find((f) => /youtube(-nocookie)?\.com\/embed\//.test(f.url()));
	if (!frame) return null;
	return frame
		.evaluate(() => {
			const v = document.querySelector('video');
			return v ? { t: v.currentTime, paused: v.paused } : null;
		})
		.catch(() => null);
}

async function ytBoth() {
	const [va, vb] = await Promise.all([ytVideo(a), ytVideo(b)]);
	return { a: va, b: vb, diff: va && vb ? Math.abs(va.t - vb.t) : Infinity };
}

const ytDrifts: number[] = [];

/** Samples A/B distance of the two embeds; both within 1.5 s (YouTube can only hard-seek). */
async function ytInSync(label: string, samples = 4) {
	for (let i = 0; i < samples; i++) {
		const s = await ytBoth();
		ytDrifts.push(s.diff);
		console.log(
			`[live] youtube ${label}: a=${s.a?.t.toFixed(2)} b=${s.b?.t.toFixed(2)} diff=${(s.diff * 1000).toFixed(0)}ms`
		);
		expect(s.diff, `${label}: A/B distance`).toBeLessThan(1.5);
		await a.waitForTimeout(700);
	}
}

const bar = (p: Page) => p.getByRole('group', { name: 'Player controls' });

test('YouTube runs under our control bar and both viewers follow it', async () => {
	await add(a, YT);
	await expect(a.getByTestId('youtube').locator('iframe')).toBeAttached({ timeout: 20_000 });
	await expect(b.getByTestId('youtube').locator('iframe')).toBeAttached({ timeout: 20_000 });
	// Both embeds running (past the frame a cold embed shows while it still buffers at 0).
	await expect
		.poll(
			async () => {
				const s = await ytBoth();
				return !!s.a && !!s.b && !s.a.paused && !s.b.paused && s.a.t > 0.3 && s.b.t > 0.3;
			},
			{ timeout: 40_000, intervals: [200] }
		)
		.toBe(true);
	// A cold embed can start later than the room's lead-in allows; that viewer then lands on
	// the room position with one correcting seek. Converged = both on the room position
	// (±0.5 s, engine idle) and within 0.5 s of each other — promptly, not after seconds.
	const playingAt = Date.now();
	await expect
		.poll(
			async () => {
				const [s, ra, rb] = await Promise.all([ytBoth(), room(a), room(b)]);
				const on = (r: typeof ra) =>
					r.state === 'in-sync' && r.drift != null && Math.abs(r.drift) < 0.5;
				return s.diff < 0.5 && on(ra) && on(rb);
			},
			{ timeout: 10_000, intervals: [200] }
		)
		.toBe(true);
	console.log(`[live] youtube converged ${Date.now() - playingAt}ms after both played`);
	// One control bar, no YouTube UI: the iframe is out of the tab order and under the shield.
	await expect(a.getByRole('group', { name: 'Player controls' })).toHaveCount(1);
	await expect(a.getByTestId('youtube').locator('iframe')).toHaveAttribute('tabindex', '-1');
	await ytInSync('playing');

	// Pause through A's bar → B's embed pauses.
	await a.getByTestId('player').hover();
	await bar(a).getByRole('button', { name: 'Pause', exact: true }).click();
	await expect
		.poll(async () => (await ytVideo(b))?.paused, { timeout: 5000, intervals: [200] })
		.toBe(true);
	expect((await room(b)).playing).toBe(false);

	// Seek through A's seek bar, ~15 s ahead, while paused → B's embed follows. (Not further:
	// headless Chrome gets no data from YouTube for far jumps, even on a bare embed page.)
	const before = (await ytVideo(a))!.t;
	const slider = bar(a).getByRole('slider', { name: 'Seek' });
	const max = Number(await slider.getAttribute('aria-valuemax'));
	const seekBar = (await bar(a).getByTestId('seek-bar').boundingBox())!;
	const to = before + 15;
	await a.mouse.click(seekBar.x + seekBar.width * (to / max), seekBar.y + seekBar.height / 2);
	await expect
		.poll(async () => (await ytVideo(b))?.t ?? 0, { timeout: 8000, intervals: [250] })
		.toBeGreaterThan(before + 10);
	await a.waitForTimeout(1000);
	const paused = await ytBoth();
	console.log(`[live] youtube paused after seek: a=${paused.a?.t} b=${paused.b?.t}`);
	expect(paused.diff).toBeLessThan(1.5);
	expect(paused.a?.paused && paused.b?.paused).toBe(true);

	// Play through A's bar → both play.
	await bar(a).getByRole('button', { name: 'Play', exact: true }).click();
	await expect
		.poll(async () => (await ytVideo(b))?.paused, { timeout: 8000, intervals: [200] })
		.toBe(false);
	await a.waitForTimeout(2000);
	await ytInSync('after play');

	// A real mouse click in the middle of B's picture changes nothing for anyone.
	const box = (await b.getByTestId('player').boundingBox())!;
	await b.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
	await b.waitForTimeout(1500);
	const [ra, rb] = await Promise.all([room(a), room(b)]);
	expect(ra.playing && rb.playing, 'room still playing').toBe(true);
	const after = await ytBoth();
	expect(after.a?.paused || after.b?.paused, 'no embed paused').toBe(false);
	await ytInSync('after a click on B', 3);
	if (process.env.E2E_OUTPUT_DIR)
		await a.screenshot({ path: `${process.env.E2E_OUTPUT_DIR}/youtube-a.png` });

	const sorted = [...ytDrifts].sort((x, y) => x - y);
	console.log(
		`[live] youtube A/B samples=${sorted.length} median=${(sorted[Math.floor(sorted.length / 2)] * 1000).toFixed(0)}ms worst=${(sorted.at(-1)! * 1000).toFixed(0)}ms`
	);
});

/** Caption text currently drawn inside a viewer's YouTube embed. */
async function captionText(p: Page) {
	const frame = p.frames().find((f) => /youtube(-nocookie)?\.com\/embed\//.test(f.url()));
	return (
		(await frame
			?.evaluate(() =>
				[...document.querySelectorAll('.ytp-caption-segment')].map((e) => e.textContent).join(' ')
			)
			.catch(() => '')) ?? ''
	);
}

/** How many of `n` samples (300 ms apart) showed captions. */
async function captionSamples(p: Page, n = 8) {
	let seen = 0;
	for (let i = 0; i < n; i++) {
		if ((await captionText(p)).trim()) seen++;
		await p.waitForTimeout(300);
	}
	return seen;
}

test('YouTube captions toggle is local and works with controls off', async () => {
	await add(a, YT_CC);
	await expect
		.poll(async () => [(await room(a)).state, (await room(b)).state].join(','), {
			timeout: 40_000,
			intervals: [500]
		})
		.toBe('in-sync,in-sync');
	const cc = bar(a).getByRole('button', { name: /captions/ });
	// The bar hides 2.5 s after the pointer stops: move it right before each click.
	const press = async () => {
		await a.getByTestId('player-shield').hover({ position: { x: 40, y: 40 } });
		await a.getByTestId('player-shield').hover({ position: { x: 60, y: 60 } });
		await cc.click({ timeout: 3000 });
	};
	await a.getByTestId('player').hover();
	await expect(cc).toBeVisible({ timeout: 15_000 });
	await expect(cc).toHaveAttribute('aria-pressed', 'false');
	expect(await captionSamples(a), 'captions off by default').toBe(0);
	await press();
	await expect(cc).toHaveAttribute('aria-pressed', 'true');
	// (Headless Chrome only gets ~45 s of this video from YouTube: all of this must happen early.)
	await expect.poll(() => captionSamples(a, 4), { timeout: 15_000 }).toBeGreaterThan(0);
	// Per viewer: B still has none.
	expect(await captionSamples(b, 4)).toBe(0);
	await press();
	await expect(cc).toHaveAttribute('aria-pressed', 'false');
	await a.waitForTimeout(800);
	expect(await captionSamples(a), 'captions off again').toBe(0);
});
