/**
 * Voice / video calls and reactions with real browsers (ARCHITECTURE §15, DESIGN §8.2–8.3):
 * two people join the room's call over WebRTC (Chrome's fake camera and microphone, see
 * playwright.config.ts), see and hear each other while the film keeps playing in sync, and
 * the call follows the `call` permission, reloads and socket drops. A third person sees who is
 * in the call without receiving media. Needs the same setup as room-sync.spec.ts.
 *
 *   npm run test:e2e -- room-call
 */
import { expect, test, type Browser, type BrowserContext, type Page } from '@playwright/test';
import {
	api,
	blur,
	createRoom,
	ensureUser,
	env,
	login,
	newE2EContext,
	onlyInMode,
	probe,
	probeBoth
} from './helpers';

test.describe.configure({ mode: 'serial' });
onlyInMode('private');

const VIEWPORT = { width: 1280, height: 800 };
const THIRD = { username: 'cal', password: 'cal-password1', displayName: 'Cal' };

let ctxA: BrowserContext;
let ctxB: BrowserContext;
let ctxC: BrowserContext | null = null;
let a: Page;
let b: Page;
let roomId: string;
let nameA = 'admin';
const nameB = 'Bea';
const drifts: number[] = [];
const setupMs: number[] = [];

/** Every WebSocket the page opens, so the test can drop the room socket like a network blip. */
function trackSockets(ctx: BrowserContext) {
	return ctx.addInitScript(() => {
		const sockets: WebSocket[] = [];
		(window as unknown as { __sockets: WebSocket[] }).__sockets = sockets;
		const Native = window.WebSocket;
		window.WebSocket = class extends Native {
			constructor(url: string | URL, protocols?: string | string[]) {
				super(url, protocols);
				sockets.push(this);
			}
		};
	});
}

/**
 * Every camera / microphone track the page obtains (`window.__tracks`), and an optional delay
 * before `getUserMedia` answers (`window.__gumDelayMs`) — like a permission prompt left open.
 */
function trackMedia(ctx: BrowserContext) {
	return ctx.addInitScript(() => {
		const w = window as unknown as { __tracks: MediaStreamTrack[]; __gumDelayMs?: number };
		w.__tracks = [];
		const md = navigator.mediaDevices;
		if (!md?.getUserMedia) return;
		const native = md.getUserMedia.bind(md);
		md.getUserMedia = async (c?: MediaStreamConstraints) => {
			const stream = await native(c);
			w.__tracks.push(...stream.getTracks());
			if (w.__gumDelayMs) await new Promise((r) => setTimeout(r, w.__gumDelayMs));
			return stream;
		};
	});
}

/** Live local tracks of `p` by kind (every track ever obtained, not only the current ones). */
const liveTracks = (p: Page) =>
	p.evaluate(() => {
		const all = (window as unknown as { __tracks: MediaStreamTrack[] }).__tracks;
		const live = all.filter((t) => t.readyState === 'live');
		return {
			audio: live.filter((t) => t.kind === 'audio').length,
			video: live.filter((t) => t.kind === 'video').length,
			total: all.length
		};
	});

const setGumDelay = (p: Page, ms: number) =>
	p.evaluate((ms) => ((window as unknown as { __gumDelayMs: number }).__gumDelayMs = ms), ms);

async function userContext(browser: Browser, user: string, pass: string) {
	const ctx = await newE2EContext(browser, VIEWPORT);
	await ctx.grantPermissions(['camera', 'microphone']);
	await trackSockets(ctx);
	await trackMedia(ctx);
	await login(ctx.request, user, pass);
	return ctx;
}

async function openRoom(page: Page) {
	await page.goto(`/room/${roomId}`);
	await expect(page.getByTestId('room')).toBeVisible({ timeout: 20_000 });
	await expect(page.getByTestId('call-bar')).toBeVisible();
}

const strip = (p: Page) => p.getByTestId('people-strip');
const tile = (p: Page, user: string) =>
	strip(p).locator(`[data-testid="person-tile"][data-user="${user}"]`);
const phase = (p: Page) => p.getByTestId('call-bar').getAttribute('data-phase');

/** Sets the pre-join toggles, then joins. */
async function join(p: Page, want: { audio: boolean; video: boolean }) {
	const bar = p.getByTestId('call-bar');
	for (const [kind, on] of [
		['mic', want.audio],
		['camera', want.video]
	] as const) {
		const t = bar.getByTestId(`toggle-${kind}`);
		if ((await t.getAttribute('aria-pressed')) !== String(on)) await t.click();
	}
	await bar.getByTestId('join-call').click();
}

/** The other person's camera picture is playing on `p`. */
async function seesVideo(p: Page, user: string) {
	const v = tile(p, user).locator('video');
	await expect(v).toHaveCount(1, { timeout: 20_000 });
	await expect
		.poll(() => v.evaluate((el: HTMLVideoElement) => el.videoWidth), { timeout: 20_000 })
		.toBeGreaterThan(0);
	const t0 = await v.evaluate((el: HTMLVideoElement) => el.currentTime);
	await expect
		.poll(() => v.evaluate((el: HTMLVideoElement) => el.currentTime), { timeout: 5000 })
		.toBeGreaterThan(t0);
}

/** Inbound audio packets over all of the page's call connections. */
function audioPackets(p: Page): Promise<number> {
	return p.evaluate(async () => {
		type Room = { call: { engine: { links: Map<string, { pc: RTCPeerConnection }> } } };
		const room = (window as unknown as { __sameframeRoom?: Room }).__sameframeRoom;
		let n = 0;
		for (const l of room?.call.engine.links.values() ?? []) {
			const stats = await l.pc.getStats();
			stats.forEach((r: { type: string; kind?: string; packetsReceived?: number }) => {
				if (r.type === 'inbound-rtp' && r.kind === 'audio') n += r.packetsReceived ?? 0;
			});
		}
		return n;
	});
}

async function hearsSomeone(p: Page) {
	const first = await audioPackets(p);
	await expect.poll(() => audioPackets(p), { timeout: 10_000 }).toBeGreaterThan(first + 20);
}

const links = (p: Page) =>
	p.evaluate(() => {
		type Room = { call: { engine: { links: Map<string, unknown>; selfId: string | null } } };
		const r = (window as unknown as { __sameframeRoom?: Room }).__sameframeRoom;
		return { count: r?.call.engine.links.size ?? -1, self: r?.call.engine.selfId ?? null };
	});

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

test.beforeAll(async ({ browser }) => {
	ctxA = await userContext(browser, env.adminUser, env.adminPass);
	await ensureUser(ctxA.request);
	await api.post(ctxA.request, '/api/admin/users', THIRD, [409]);
	const me = await api.get<{ user: { displayName: string } }>(ctxA.request, '/api/auth/me');
	nameA = me.user.displayName;
	ctxB = await userContext(browser, env.userName, env.userPass);
	roomId = await createRoom(ctxA.request, `E2E call ${new Date().toISOString().slice(11, 19)}`);
	a = await ctxA.newPage();
	b = await ctxB.newPage();
	await openRoom(a);
	await openRoom(b);
	// The film plays during the whole call.
	await a.evaluate(
		(url) =>
			(
				window as unknown as { __sameframeRoom: { addUrl(u: string, m: string): boolean } }
			).__sameframeRoom.addUrl(url, 'now'),
		`${env.media}/long.mp4`
	);
	await expect
		.poll(async () => {
			const s = await probeBoth(a, b);
			return !s.a.paused && !s.b.paused && s.diff < 0.3;
		})
		.toBe(true);
});

test.afterAll(async () => {
	const sorted = [...drifts].sort((x, y) => x - y);
	if (sorted.length) {
		console.log(
			`[call] film drift during the call: samples=${sorted.length} ` +
				`median=${(sorted[Math.floor(sorted.length / 2)] * 1000).toFixed(0)}ms ` +
				`worst=${(sorted.at(-1)! * 1000).toFixed(0)}ms; call setup ${setupMs.map((x) => `${x}ms`).join(', ')}`
		);
	}
	await ctxC?.close();
	await ctxA?.close();
	await ctxB?.close();
});

test('1. both join; each sees and hears the other', async () => {
	// Before joining: mic on, camera off by default; the strip lists both, nobody in the call.
	await expect(a.getByTestId('toggle-mic')).toHaveAttribute('aria-pressed', 'true');
	await expect(a.getByTestId('toggle-camera')).toHaveAttribute('aria-pressed', 'false');
	await expect(strip(a).locator('[data-testid="person-chip"]')).toHaveCount(2);

	await join(a, { audio: true, video: true });
	await expect.poll(() => phase(a)).toBe('in');
	await expect(tile(a, nameA)).toBeVisible(); // your own tile ("You")
	await expect(tile(a, nameA).locator('video')).toHaveCount(1);

	const t0 = Date.now();
	await join(b, { audio: true, video: true });
	await seesVideo(a, nameB);
	await seesVideo(b, nameA);
	setupMs.push(Date.now() - t0);
	await hearsSomeone(a);
	await hearsSomeone(b);
	await expect(tile(a, nameB)).toHaveAttribute('data-link', 'connected');
	expect((await links(a)).count).toBe(1);
});

test('2. camera off and mic mute on A show on B’s tile', async () => {
	const bar = a.getByTestId('call-bar');
	await bar.getByTestId('toggle-camera').click();
	await expect(tile(b, nameA)).toHaveAttribute('data-video', 'false');
	await expect(tile(b, nameA).locator('video')).toHaveCount(0);
	// The camera light goes off: A's camera track is stopped.
	expect(
		await a.evaluate(() => {
			type Room = { call: { engine: { cam: MediaStreamTrack | null } } };
			return (window as unknown as { __sameframeRoom: Room }).__sameframeRoom.call.engine.cam;
		})
	).toBeNull();
	await bar.getByTestId('toggle-mic').click();
	await expect(tile(b, nameA)).toHaveAttribute('data-muted', 'true');
	// Back on: no renegotiation needed, the picture returns.
	await bar.getByTestId('toggle-mic').click();
	await bar.getByTestId('toggle-camera').click();
	await expect(tile(b, nameA)).toHaveAttribute('data-muted', 'false');
	await seesVideo(b, nameA);
});

test('3. the film keeps playing in sync during the call', async () => {
	await a.waitForTimeout(2000);
	await assertInSync('during the call', 8);
	const s = await probe(b);
	expect(s.playing && !s.paused).toBe(true);
});

test('4. revoking mic and camera takes B out of the call; allowing again lets B re-join', async () => {
	await a.getByRole('tab', { name: /People/ }).click();
	const glyph = a.getByRole('button', { name: `Mic and camera for ${nameB}` });
	await expect(glyph).toHaveAttribute('aria-pressed', 'true');
	await glyph.click();
	await expect.poll(() => phase(b)).toBe('idle');
	await expect(b.getByTestId('call-status')).toHaveAttribute('data-state', 'forbidden');
	await expect(b.getByTestId('call-status')).toContainText('Mic and camera are turned off for you');
	await expect(b.getByText('no longer allowed to use mic and camera')).toBeVisible();
	await expect(b.getByTestId('join-call')).toHaveAttribute('aria-disabled', 'true');
	// B's camera and microphone are released.
	expect(
		await b.evaluate(() => {
			type Room = { call: { engine: { mic: unknown; cam: unknown } } };
			const e = (window as unknown as { __sameframeRoom: Room }).__sameframeRoom.call.engine;
			return e.mic === null && e.cam === null;
		})
	).toBe(true);
	// A sees B as watching only.
	await expect(strip(a).locator(`[data-testid="person-chip"][data-user="${nameB}"]`)).toBeVisible();
	expect((await links(a)).count).toBe(0);

	await glyph.click();
	await expect(b.getByTestId('join-call')).not.toHaveAttribute('aria-disabled', 'true');
	await join(b, { audio: true, video: true });
	await seesVideo(a, nameB);
	await seesVideo(b, nameA);
	await a.getByRole('tab', { name: /Chat/ }).click();
});

test('5. a full reload leaves the call; joining again needs a click', async () => {
	await a.reload();
	await expect(a.getByTestId('room')).toBeVisible({ timeout: 20_000 });
	await expect(a.getByTestId('call-bar')).toHaveAttribute('data-phase', 'idle');
	await a.waitForTimeout(1500);
	expect(await phase(a)).toBe('idle');
	await expect(strip(b).locator(`[data-testid="person-chip"][data-user="${nameA}"]`)).toBeVisible();
	await join(a, { audio: true, video: true });
	await seesVideo(a, nameB);
	await seesVideo(b, nameA);
});

test('6. after a dropped socket the call re-joins by itself', async () => {
	const before = await links(a);
	expect(before.count).toBe(1);
	await a.evaluate(() => {
		for (const ws of (window as unknown as { __sockets: WebSocket[] }).__sockets)
			if (ws.url.includes('/ws') && ws.readyState === 1) ws.close(4000, 'e2e drop');
	});
	await expect.poll(async () => (await links(a)).self, { timeout: 20_000 }).not.toBe(before.self);
	await expect.poll(() => phase(a), { timeout: 20_000 }).toBe('in');
	// Same mic / camera state as before the drop.
	await expect(a.getByTestId('toggle-camera')).toHaveAttribute('aria-pressed', 'true');
	await seesVideo(b, nameA);
	await seesVideo(a, nameB);
	await hearsSomeone(b);
});

test('7. someone who does not join sees who is in the call but receives no media', async ({
	browser
}) => {
	ctxC = await userContext(browser, THIRD.username, THIRD.password);
	const c = await ctxC.newPage();
	await openRoom(c);
	await expect(tile(c, nameA)).toBeVisible();
	await expect(tile(c, nameB)).toBeVisible();
	await expect(tile(c, nameA)).toHaveAttribute('data-link', 'none');
	await c.waitForTimeout(1500);
	await expect(strip(c).locator('video')).toHaveCount(0);
	expect((await links(c)).count).toBe(0);
	await expect(
		strip(c).locator(`[data-testid="person-chip"][data-user="${THIRD.displayName}"]`)
	).toBeVisible();
	await c.close();
});

test('8. a reaction goes from A to B', async () => {
	await blur(a);
	await a.locator('.a-side').getByTestId('react-button').click();
	await a.getByRole('button', { name: 'React with 🎉' }).click();
	await expect(b.locator('[data-testid="reaction"][data-emoji="🎉"]')).toHaveCount(1, {
		timeout: 3000
	});
	await expect(b.locator('[data-testid="reaction"]')).toHaveCount(0, { timeout: 5000 });
	await a.keyboard.press('Escape');
});

test('9. leaving stops the devices; the other side drops the tile', async () => {
	await a.getByTestId('leave-call').click();
	await expect.poll(() => phase(a)).toBe('idle');
	await expect(strip(b).locator(`[data-testid="person-chip"][data-user="${nameA}"]`)).toBeVisible();
	expect(
		await a.evaluate(() => {
			type Room = { call: { engine: { mic: unknown; cam: unknown; links: Map<string, unknown> } } };
			const e = (window as unknown as { __sameframeRoom: Room }).__sameframeRoom.call.engine;
			return e.mic === null && e.cam === null && e.links.size === 0;
		})
	).toBe(true);
	await assertInSync('after the call', 3);
});

test('10. an insecure origin explains instead of offering to join', async ({ browser }) => {
	const ctx = await newE2EContext(browser, VIEWPORT);
	await ctx.addInitScript(() => {
		Object.defineProperty(window, 'isSecureContext', { value: false });
		Object.defineProperty(navigator, 'mediaDevices', { value: undefined });
	});
	await login(ctx.request, THIRD.username, THIRD.password);
	const p = await ctx.newPage();
	await p.goto(`/room/${roomId}`);
	await expect(p.getByTestId('room')).toBeVisible({ timeout: 20_000 });
	await expect(p.getByTestId('call-status')).toHaveAttribute('data-state', 'insecure');
	await expect(p.getByTestId('call-status')).toContainText('Calls need HTTPS');
	await expect(p.getByTestId('join-call')).toHaveCount(0);
	await ctx.close();
});

test('11. a blocked camera / microphone says how to allow it', async ({ browser }) => {
	const ctx = await newE2EContext(browser, VIEWPORT);
	await ctx.addInitScript(() => {
		navigator.mediaDevices.getUserMedia = () =>
			Promise.reject(new DOMException('Permission denied', 'NotAllowedError'));
	});
	await login(ctx.request, THIRD.username, THIRD.password);
	const p = await ctx.newPage();
	await p.goto(`/room/${roomId}`);
	await expect(p.getByTestId('room')).toBeVisible({ timeout: 20_000 });
	await p.getByTestId('join-call').click();
	await expect(p.getByTestId('call-status')).toHaveAttribute('data-state', 'denied');
	await expect(p.getByTestId('call-status')).toContainText('site settings');
	expect(await phase(p)).toBe('idle');
	await ctx.close();
});

test('12. double-clicking the camera while it starts, then off: no camera stays on', async () => {
	await join(a, { audio: true, video: false });
	await expect.poll(() => phase(a)).toBe('in');
	const cam = a.getByTestId('call-bar').getByTestId('toggle-camera');
	// The camera takes a while to start (an open permission prompt): two clicks meanwhile.
	await setGumDelay(a, 1000);
	await cam.dblclick();
	await a.waitForTimeout(1500);
	await setGumDelay(a, 0);
	if ((await cam.getAttribute('aria-pressed')) === 'true') await cam.click();
	await expect(cam).toHaveAttribute('aria-pressed', 'false');
	await expect.poll(async () => (await liveTracks(a)).video).toBe(0);
	await expect(tile(b, nameA)).toHaveAttribute('data-video', 'false');
	// The microphone is still the one in use.
	expect((await liveTracks(a)).audio).toBe(1);
});

test('13. leaving while the camera is starting leaves no device on', async () => {
	const cam = a.getByTestId('call-bar').getByTestId('toggle-camera');
	await setGumDelay(a, 1000);
	await cam.click();
	await a.getByTestId('leave-call').click();
	await expect.poll(() => phase(a)).toBe('idle');
	await a.waitForTimeout(1500);
	await setGumDelay(a, 0);
	expect(await liveTracks(a)).toMatchObject({ audio: 0, video: 0 });
});

test('14. join → leave → join in quick succession ends in the call', async () => {
	await a.evaluate(() => {
		type Call = {
			setJoinWith(p: { audio: boolean; video: boolean }): void;
			join(): Promise<void>;
			leave(): void;
		};
		const call = (window as unknown as { __sameframeRoom: { call: Call } }).__sameframeRoom.call;
		call.setJoinWith({ audio: false, video: false });
		// All three go out before the server's first answer comes back.
		void call.join();
		call.leave();
		void call.join();
	});
	await expect.poll(() => phase(a)).toBe('in');
	const first = await links(a);
	// It stays in: the answers to the superseded join don't end the new session.
	await a.waitForTimeout(2000);
	expect(await phase(a)).toBe('in');
	expect((await links(a)).self).toBe(first.self);
	await expect(tile(b, nameA)).toBeVisible();
	await expect(tile(b, nameA)).toHaveAttribute('data-link', 'connected', { timeout: 20_000 });
	await a.getByTestId('leave-call').click();
	await expect.poll(() => phase(a)).toBe('idle');
	await a.evaluate(() => {
		type Call = { setJoinWith(p: { audio: boolean; video: boolean }): void };
		const call = (window as unknown as { __sameframeRoom: { call: Call } }).__sameframeRoom.call;
		call.setJoinWith({ audio: true, video: false });
	});
});
