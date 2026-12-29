/**
 * YouTube's own player ("YouTube controls", the default mode), live: every action is REAL mouse
 * or keyboard input inside the cross-origin YouTube frame, and every check reads the embeds' own
 * <video> elements. Viewers: A (owner), B (member, control by default), C (member without
 * control). Opt-in: `E2E_LIVE=1 npm run test:e2e -- room-youtube-native`.
 *
 * Headless Chrome only gets about the first minute of a YouTube video (later data is refused),
 * so every test starts from a few seconds in and keeps its seeks short.
 */
import { expect, test, type BrowserContext, type Frame, type Page } from '@playwright/test';
import {
	api,
	blur,
	createRoom,
	ensureUser,
	env,
	login,
	newE2EContext,
	onlyInMode
} from './helpers';

test.describe.configure({ mode: 'serial' });
onlyInMode('private');
test.skip(!process.env.E2E_LIVE, 'set E2E_LIVE=1 to test live YouTube');

const YT = process.env.E2E_YOUTUBE_URL ?? 'https://www.youtube.com/watch?v=aqz-KE-bpKQ';
const C_USER = { username: 'cid', password: 'cid-password1', displayName: 'Cid' };
const NO_CONTROL = 'Only people with control can play, pause or seek.';

let ctxA: BrowserContext;
let ctxB: BrowserContext;
let ctxC: BrowserContext;
let a: Page;
let b: Page;
let c: Page;
let roomId: string;

/** Results printed at the end (pause propagation, convergence, steady distance). */
const stats = { pauseMs: [] as number[], convergeMs: [] as number[], steady: [] as number[] };

/**
 * Instrumentation, installed in every frame: the page records the playback commands it sends;
 * the YouTube frame records every `seeking` of its <video>; C's page counts no-control notices.
 */
async function instrument(ctx: BrowserContext) {
	await ctx.addInitScript(() => {
		const w = window as unknown as Record<string, unknown>;
		if (/(^|\.)youtube(-nocookie)?\.com$/.test(location.hostname)) {
			w.__seeks = [];
			document.addEventListener(
				'seeking',
				(e) =>
					(w.__seeks as unknown[]).push({
						at: Date.now(),
						t: (e.target as HTMLVideoElement).currentTime
					}),
				true
			);
			return;
		}
		if (window.top !== window) return;
		w.__sent = [];
		const proto = WebSocket.prototype;
		const send = Reflect.get(proto, 'send') as (this: WebSocket, d: unknown) => void;
		Reflect.set(proto, 'send', function (this: WebSocket, d: unknown) {
			try {
				const m = typeof d === 'string' ? (JSON.parse(d) as { t?: string }) : {};
				if (m.t && ['play', 'pause', 'seek', 'rate'].includes(m.t))
					(w.__sent as unknown[]).push({ ...m, at: Date.now() });
			} catch {
				/* not JSON */
			}
			send.call(this, d);
		});
		w.__notices = 0;
		new MutationObserver((ms) => {
			for (const m of ms)
				for (const n of m.addedNodes)
					if (
						n instanceof HTMLElement &&
						n.matches('[data-testid="player-chip"]') &&
						n.textContent?.includes('Only people with control')
					)
						w.__notices = (w.__notices as number) + 1;
		}).observe(document, { subtree: true, childList: true });
	});
}

type Sent = { t: string; position?: number; rate?: number; at: number };
const sent = (p: Page) =>
	p.evaluate(() => (window as unknown as { __sent: Sent[] }).__sent.map((s) => s.t));
const clearSent = (p: Page) =>
	p.evaluate(() => {
		(window as unknown as { __sent: unknown[] }).__sent = [];
	});
const notices = (p: Page) =>
	p.evaluate(() => (window as unknown as { __notices: number }).__notices);

function frameOf(p: Page): Frame | null {
	return p.frames().find((f) => /youtube(-nocookie)?\.com\/embed\//.test(f.url())) ?? null;
}

type V = { t: number; paused: boolean; rate: number };
async function ytv(p: Page): Promise<V | null> {
	const f = frameOf(p);
	if (!f) return null;
	return f
		.evaluate(() => {
			const v = document.querySelector('video');
			return v ? { t: v.currentTime, paused: v.paused, rate: v.playbackRate } : null;
		})
		.catch(() => null);
}

async function seeks(p: Page): Promise<number> {
	return (
		(await frameOf(p)
			?.evaluate(() => (window as unknown as { __seeks: unknown[] }).__seeks.length)
			.catch(() => 0)) ?? 0
	);
}

type R = {
	sync: { state: string; drift: number | null };
	playback: { playing: boolean; rate: number };
	position(): number;
};
const room = (p: Page) =>
	p.evaluate(() => {
		const r = (window as unknown as { __sameframeRoom?: R }).__sameframeRoom;
		return {
			state: r?.sync.state,
			drift: r?.sync.drift ?? null,
			playing: !!r?.playback.playing,
			rate: r?.playback.rate ?? 1,
			position: r?.position() ?? 0
		};
	});

/** The YouTube iframe's box in page coordinates. */
async function frameBox(p: Page) {
	return (await p.getByTestId('youtube').locator('iframe').boundingBox())!;
}

/** A real click on the picture (above the centre, where YouTube's centre button is not). */
async function clickVideo(p: Page) {
	const box = await frameBox(p);
	await p.mouse.click(box.x + box.width * 0.5, box.y + box.height * 0.37);
}

/** Moves the real mouse over the frame so YouTube shows its controls. */
async function wake(p: Page) {
	const box = await frameBox(p);
	await p.mouse.move(box.x + box.width * 0.3, box.y + box.height * 0.5);
	await p.mouse.move(box.x + box.width * 0.32, box.y + box.height * 0.52, { steps: 3 });
	await p.waitForTimeout(250);
}

const progressBar = (f: Frame) =>
	f.locator('.ytPlayerProgressBarDragContainer, .ytp-progress-bar').first();
const playButton = (f: Frame) =>
	f.locator('button.player-control-play-pause-icon, button.ytp-play-button').first();

/** A real click on YouTube's seek bar at `seconds`. */
async function clickSeekBar(p: Page, seconds: number) {
	const f = frameOf(p)!;
	await wake(p);
	const bar = (await progressBar(f).boundingBox())!;
	const d = await duration(p);
	await p.mouse.click(bar.x + bar.width * (seconds / d), bar.y + bar.height / 2);
}

async function duration(p: Page): Promise<number> {
	return (
		(await frameOf(p)
			?.evaluate(() => document.querySelector('video')?.duration ?? 634)
			.catch(() => 634)) ?? 634
	);
}

/** All given viewers' embeds play within 0.5 s of each other, engines in sync. */
async function inSync(pages: Page[], timeout = 15_000) {
	await expect
		.poll(
			async () => {
				const vs = await Promise.all(pages.map(ytv));
				const rs = await Promise.all(pages.map(room));
				if (vs.some((v) => !v || v.paused)) return false;
				const ts = vs.map((v) => v!.t);
				return (
					Math.max(...ts) - Math.min(...ts) < 0.5 &&
					rs.every((r) => r.playing && r.state === 'in-sync')
				);
			},
			{ timeout, intervals: [200] }
		)
		.toBe(true);
}

/** Room back to playing from `pos`, everyone in sync, counters cleared (setup, not under test). */
async function reset(pages: Page[], pos = 5) {
	await a.evaluate((p) => {
		const r = (
			window as unknown as { __sameframeRoom: R & { play(p: number): void; seek(p: number): void } }
		).__sameframeRoom;
		if (r.playback.playing) r.seek(p);
		else r.play(p);
	}, pos);
	await inSync(pages, 20_000);
	await Promise.all(pages.map(clearSent));
}

/** Samples A/B distance a few times (steady playback). */
async function steady(label: string, n = 4) {
	for (let i = 0; i < n; i++) {
		const [va, vb] = await Promise.all([ytv(a), ytv(b)]);
		const d = Math.abs(va!.t - vb!.t);
		stats.steady.push(d);
		console.log(
			`[yt-native] ${label}: a=${va!.t.toFixed(2)} b=${vb!.t.toFixed(2)} diff=${(d * 1000).toFixed(0)}ms`
		);
		expect(d, `${label}: A/B distance`).toBeLessThan(0.5);
		await a.waitForTimeout(600);
	}
}

test.beforeAll(async ({ browser }) => {
	ctxA = await newE2EContext(browser, { width: 1280, height: 800 });
	await login(ctxA.request, env.adminUser, env.adminPass);
	await ensureUser(ctxA.request);
	await api.post(ctxA.request, '/api/admin/users', C_USER, [409]);
	ctxB = await newE2EContext(browser, { width: 1280, height: 800 });
	await login(ctxB.request, env.userName, env.userPass);
	ctxC = await newE2EContext(browser, { width: 1280, height: 800 });
	await login(ctxC.request, C_USER.username, C_USER.password);
	for (const ctx of [ctxA, ctxB, ctxC]) await instrument(ctx);
	roomId = await createRoom(ctxA.request, 'E2E YouTube controls');
	a = await ctxA.newPage();
	b = await ctxB.newPage();
	await a.goto(`/room/${roomId}`);
	await b.goto(`/room/${roomId}`);
	await expect(a.getByTestId('room')).toBeVisible();
	await expect(b.getByTestId('room')).toBeVisible();
	const bar = a.locator('.a-info');
	await bar.getByLabel('Media link').fill(YT);
	await bar.getByTestId('add-preview').getByRole('button', { name: 'Play now' }).click();
	await blur(a);
	await expect(a.getByTestId('youtube')).toHaveAttribute('data-mode', 'native', {
		timeout: 20_000
	});
	const started = Date.now();
	await inSync([a, b], 40_000);
	console.log(`[yt-native] start: both in sync ${Date.now() - started}ms after the add`);
});

test.afterAll(async () => {
	const med = (xs: number[]) => [...xs].sort((x, y) => x - y)[Math.floor(xs.length / 2)] ?? NaN;
	console.log(
		`[yt-native] SUMMARY pause propagation ms=${JSON.stringify(stats.pauseMs)} ` +
			`convergence after seek ms=${JSON.stringify(stats.convergeMs)} ` +
			`steady A/B n=${stats.steady.length} median=${(med(stats.steady) * 1000).toFixed(0)}ms ` +
			`worst=${(Math.max(...stats.steady) * 1000).toFixed(0)}ms`
	);
	await ctxA?.close();
	await ctxB?.close();
	await ctxC?.close();
});

test('YouTube controls: no shield, no Sameframe bar, a focusable frame and the strip', async () => {
	await expect(a.getByTestId('player-shield')).toHaveCount(0);
	await expect(a.getByRole('group', { name: 'Player controls' })).toHaveCount(0);
	await expect(a.getByTestId('youtube-strip')).toBeVisible();
	await expect(a.getByTestId('youtube-mode')).toHaveText(/YouTube controls/);
	await expect(a.getByTestId('youtube').locator('iframe')).not.toHaveAttribute('tabindex', '-1');
	await steady('playing');
});

test('1. A clicks the picture → both pause and STAY paused', async () => {
	await reset([a, b]);
	await a.waitForTimeout(1500);
	const t0 = Date.now();
	await clickVideo(a);
	await expect
		.poll(async () => (await ytv(b))?.paused, { timeout: 5000, intervals: [50] })
		.toBe(true);
	const ms = Date.now() - t0;
	stats.pauseMs.push(ms);
	console.log(`[yt-native] pause reached B ${ms}ms after the click`);
	// The original bug: the engine resumed a paused YouTube player. Watch for 5 s.
	for (let i = 0; i < 20; i++) {
		const [va, vb, ra] = await Promise.all([ytv(a), ytv(b), room(a)]);
		expect(va!.paused && vb!.paused, `still paused after ${i * 250}ms`).toBe(true);
		expect(ra.playing).toBe(false);
		await a.waitForTimeout(250);
	}
	const [va, vb] = await Promise.all([ytv(a), ytv(b)]);
	expect(Math.abs(va!.t - vb!.t)).toBeLessThan(0.5);
	expect(await sent(a)).toEqual(['pause']);
	expect(await sent(b)).toEqual([]);
});

test('2. A clicks again → both play, together', async () => {
	await clearSent(a);
	await clickVideo(a);
	await expect
		.poll(async () => (await ytv(b))?.paused, { timeout: 5000, intervals: [100] })
		.toBe(false);
	await inSync([a, b]);
	await steady('after resume');
	expect(await sent(a)).toEqual(['play']);
	expect(await sent(b)).toEqual([]);
});

test('2b. Keys: inside the frame YouTube handles them; outside, Sameframe’s shortcuts', async () => {
	await reset([a, b]);
	// Focus inside the frame (a click there toggles playback; the second one restores it).
	await clickVideo(a);
	await expect.poll(async () => (await ytv(b))?.paused, { timeout: 5000 }).toBe(true);
	await clickVideo(a);
	await inSync([a, b]);
	await clearSent(a);
	await a.keyboard.press('k');
	await expect.poll(async () => (await ytv(b))?.paused, { timeout: 5000 }).toBe(true);
	expect(await sent(a)).toEqual(['pause']);
	await a.keyboard.press('k');
	await inSync([a, b]);
	expect(await sent(a)).toEqual(['pause', 'play']);
	// Focus outside the frame: the page's own shortcut.
	await a.getByTestId('sync-status').click();
	await clearSent(a);
	await a.keyboard.press('k');
	await expect.poll(async () => (await ytv(b))?.paused, { timeout: 5000 }).toBe(true);
	await expect.poll(async () => (await ytv(a))?.paused, { timeout: 5000 }).toBe(true);
	expect(await sent(a)).toEqual(['pause']);
	await a.keyboard.press('k');
	await inSync([a, b]);
	expect(await sent(a)).toEqual(['pause', 'play']);
});

test('3. A clicks the seek bar → both jump there and keep playing, no ping-pong', async () => {
	await reset([a, b]);
	const [sa0, sb0] = await Promise.all([seeks(a), seeks(b)]);
	const t0 = Date.now();
	await clickSeekBar(a, 30);
	await expect
		.poll(async () => (await ytv(b))?.t ?? 0, { timeout: 8000, intervals: [100] })
		.toBeGreaterThan(25);
	await inSync([a, b]);
	stats.convergeMs.push(Date.now() - t0);
	console.log(`[yt-native] seek bar: both in sync ${Date.now() - t0}ms after the click`);
	const [sa1, sb1] = await Promise.all([seeks(a), seeks(b)]);
	await steady('after seek bar', 5);
	const [sa2, sb2] = await Promise.all([seeks(a), seeks(b)]);
	console.log(
		`[yt-native] seeks: A ${sa1 - sa0} (+${sa2 - sa1} later), B ${sb1 - sb0} (+${sb2 - sb1} later)`
	);
	// A: YouTube's own seek (+ at most one start correction). B: the room seek (+ at most one
	// landing correction). Nothing after convergence.
	expect(sa1 - sa0).toBeLessThanOrEqual(2);
	expect(sb1 - sb0).toBeGreaterThanOrEqual(1);
	expect(sb1 - sb0).toBeLessThanOrEqual(2);
	expect(sa2 - sa1 + (sb2 - sb1)).toBe(0);
	expect(await sent(a)).toEqual(['seek']);
	expect(await sent(b)).toEqual([]);
	expect((await room(b)).playing).toBe(true);
});

test('4. A drags the seek bar → one seek for the room', async () => {
	await reset([a, b]);
	const f = frameOf(a)!;
	await wake(a);
	const bar = (await progressBar(f).boundingBox())!;
	const d = await duration(a);
	const y = bar.y + bar.height / 2;
	const x = (s: number) => bar.x + bar.width * (s / d);
	await a.mouse.move(x(8), y);
	await a.mouse.down();
	for (let s = 10; s <= 26; s += 2) {
		await a.mouse.move(x(s), y, { steps: 2 });
		await a.waitForTimeout(80);
	}
	await a.mouse.up();
	await expect
		.poll(async () => (await ytv(b))?.t ?? 0, { timeout: 8000, intervals: [100] })
		.toBeGreaterThan(22);
	await inSync([a, b]);
	expect(await sent(a)).toEqual(['seek']);
	expect(await sent(b)).toEqual([]);
});

test('5. B (member with control) pauses with YouTube’s button → A pauses', async () => {
	await reset([a, b]);
	const f = frameOf(b)!;
	await wake(b);
	await playButton(f).click();
	await expect
		.poll(async () => (await ytv(a))?.paused, { timeout: 5000, intervals: [100] })
		.toBe(true);
	await b.waitForTimeout(2000);
	expect((await ytv(a))?.paused && (await ytv(b))?.paused).toBe(true);
	expect(await sent(b)).toEqual(['pause']);
	expect(await sent(a)).toEqual([]);
	// And resumes with the same button.
	await wake(b);
	await playButton(f).click();
	await inSync([a, b]);
	expect(await sent(b)).toEqual(['pause', 'play']);
});

test('6. C without control: pause and seek snap back; A and B never change', async () => {
	c = await ctxC.newPage();
	await c.goto(`/room/${roomId}`);
	await expect(c.getByTestId('room')).toBeVisible();
	const cId = await c.evaluate(
		() =>
			(window as unknown as { __sameframeRoom: { self: { userId: string } | null } })
				.__sameframeRoom.self?.userId
	);
	expect(cId).toBeTruthy();
	await a.evaluate(
		(id) =>
			(
				window as unknown as { __sameframeRoom: { setPerms(id: string, o: object): void } }
			).__sameframeRoom.setPerms(id, {
				control: false
			}),
		cId!
	);
	await expect(c.getByTestId('view-only')).toBeVisible({ timeout: 5000 });
	await reset([a, b, c]);
	await c.waitForTimeout(1000);

	// Watch A and B the whole time: they must keep playing.
	let watching = true;
	const watch = (async () => {
		while (watching) {
			const [va, vb] = await Promise.all([ytv(a), ytv(b)]);
			expect(va!.paused || vb!.paused, 'A / B paused').toBe(false);
			await a.waitForTimeout(150);
		}
	})();

	await clickVideo(c);
	const t0 = Date.now();
	await expect
		.poll(async () => (await ytv(c))?.paused, { timeout: 2000, intervals: [50] })
		.toBe(true);
	await expect
		.poll(async () => (await ytv(c))?.paused, { timeout: 2000, intervals: [50] })
		.toBe(false);
	console.log(`[yt-native] C pause put back after ${Date.now() - t0}ms`);
	expect(Date.now() - t0).toBeLessThan(1500);
	await expect(c.getByTestId('player-chip')).toHaveText(NO_CONTROL);

	const before = (await ytv(c))!.t;
	await clickSeekBar(c, before + 15);
	const t1 = Date.now();
	await expect
		.poll(
			async () => {
				const [vc, va] = await Promise.all([ytv(c), ytv(a)]);
				return !!vc && !!va && !vc.paused && Math.abs(vc.t - va.t) < 0.6;
			},
			{ timeout: 1500, intervals: [100] }
		)
		.toBe(true);
	console.log(`[yt-native] C seek put back after ${Date.now() - t1}ms`);
	await c.waitForTimeout(1500);
	watching = false;
	await watch;
	expect(await sent(c)).toEqual([]);
	expect(await sent(a)).toEqual([]);
	expect(await sent(b)).toEqual([]);
	expect(await notices(c), 'one notice for both attempts (4 s throttle)').toBe(1);
	const [ra, rb] = await Promise.all([room(a), room(b)]);
	expect(ra.playing && rb.playing).toBe(true);
	await c.close();
});

test('7. A changes speed in YouTube’s gear menu → the room rate changes for B', async () => {
	await reset([a, b]);
	const f = frameOf(a)!;
	await wake(a);
	await f.locator('button.player-settings-icon, button.ytp-settings-button').first().click();
	await f
		.getByText(/^(Speed|Playback speed)$/)
		.first()
		.click();
	await f
		.getByText(/^1\.5x?$/)
		.first()
		.click();
	await expect.poll(async () => (await room(b)).rate, { timeout: 5000 }).toBe(1.5);
	await expect.poll(async () => (await ytv(b))?.rate, { timeout: 5000 }).toBe(1.5);
	expect(await sent(a)).toEqual(['rate']);
	await a.keyboard.press('Escape');
	await inSync([a, b]);
	// Back to normal (setup).
	await a.evaluate(() =>
		(
			window as unknown as { __sameframeRoom: { setRate(r: number): void } }
		).__sameframeRoom.setRate(1)
	);
	await expect.poll(async () => (await ytv(b))?.rate, { timeout: 5000 }).toBe(1);
	await expect.poll(async () => (await ytv(a))?.rate, { timeout: 5000 }).toBe(1);
});

test('8. B buffers (video data stalled) → nobody pauses, B sends nothing, then catches up', async () => {
	await reset([a, b]);
	let stalled = true;
	const hold = /googlevideo\.com\/videoplayback/;
	await ctxB.route(hold, async (r) => {
		while (stalled) await new Promise((x) => setTimeout(x, 100));
		await r.continue().catch(() => {});
	});
	// A cold start needs data: reload B while its video data is held back.
	await b.reload();
	await expect(b.getByTestId('room')).toBeVisible();
	await expect(b.getByTestId('youtube').locator('iframe')).toBeAttached({ timeout: 20_000 });
	await b.waitForTimeout(6000);
	const vb = await ytv(b);
	console.log(`[yt-native] B while stalled: ${JSON.stringify(vb)} state=${(await room(b)).state}`);
	expect((await ytv(a))?.paused).toBe(false);
	expect((await room(a)).playing).toBe(true);
	stalled = false;
	await ctxB.unroute(hold);
	const t0 = Date.now();
	await inSync([a, b], 30_000);
	console.log(`[yt-native] B caught up ${Date.now() - t0}ms after the data came back`);
	expect(await sent(b)).toEqual([]);
	expect(await sent(a)).toEqual([]);
});

test('9. Rapid input: A pauses and resumes 5 times quickly → one consistent state', async () => {
	await reset([a, b]);
	for (let i = 0; i < 10; i++) {
		await clickVideo(a);
		await a.waitForTimeout(150);
	}
	await a.waitForTimeout(3000);
	const snap = async () => {
		const [va, vb, ra, rb] = await Promise.all([ytv(a), ytv(b), room(a), room(b)]);
		return {
			pa: va!.paused,
			pb: vb!.paused,
			ra: ra.playing,
			rb: rb.playing,
			d: Math.abs(va!.t - vb!.t)
		};
	};
	const first = await snap();
	console.log(
		`[yt-native] after rapid input: ${JSON.stringify(first)} sent=${JSON.stringify(await sent(a))}`
	);
	// Everyone agrees with the room, and it stays that way (no oscillation).
	for (let i = 0; i < 10; i++) {
		const s = await snap();
		expect(s.ra).toBe(first.ra);
		expect(s.rb).toBe(first.ra);
		expect(s.pa).toBe(!first.ra);
		expect(s.pb).toBe(!first.ra);
		await a.waitForTimeout(300);
	}
	if (first.ra) await inSync([a, b]);
	else expect(first.d).toBeLessThan(0.5);
});

test('10. B switches to Sameframe controls and back → B re-syncs each time; A unaffected', async () => {
	await reset([a, b]);
	await b.getByTestId('youtube-mode').click();
	await b.getByRole('menuitem', { name: /Sameframe controls/ }).click();
	await expect(b.getByTestId('youtube')).toHaveAttribute('data-mode', 'sameframe');
	await expect(b.getByTestId('player-shield')).toBeVisible();
	await inSync([a, b], 20_000);
	expect(await b.evaluate(() => localStorage.getItem('sameframe.youtube.mode'))).toBe('sameframe');
	// The choice survives a reload.
	await b.reload();
	await expect(b.getByTestId('youtube')).toHaveAttribute('data-mode', 'sameframe', {
		timeout: 20_000
	});
	await inSync([a, b], 30_000);
	// Back through the button in Sameframe's bar.
	await b.getByTestId('player').hover();
	await b.getByTestId('youtube-mode').click();
	await b.getByRole('menuitem', { name: /YouTube controls/ }).click();
	await expect(b.getByTestId('youtube')).toHaveAttribute('data-mode', 'native');
	await inSync([a, b], 20_000);
	expect(await sent(a)).toEqual([]);
	expect(await sent(b)).toEqual([]);
	expect((await room(a)).playing).toBe(true);
});

test('11. A reloads mid-playback → joins in sync and sends no command', async () => {
	await reset([a, b]);
	await a.reload();
	await expect(a.getByTestId('room')).toBeVisible();
	const t0 = Date.now();
	await inSync([a, b], 30_000);
	console.log(`[yt-native] A back in sync ${Date.now() - t0}ms after the reload`);
	await steady('after reload', 3);
	expect(await sent(a)).toEqual([]);
	expect(await sent(b)).toEqual([]);
});
