/**
 * Subtitles (DESIGN §9.2, ARCHITECTURE §16), against a running Sameframe with ffmpeg:
 * library uploads with the encoding fix, per-viewer choice in a room with two viewers, live
 * track changes, local files, fullscreen menus and rights.
 *
 *   E2E_MEDIA_DIR=… (needs long.mp4)  E2E_SHOTS_DIR=… (optional: screenshots)
 */
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { homedir } from 'node:os';
import path from 'node:path';
import { expect, test, type BrowserContext, type Page } from '@playwright/test';
import {
	api,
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
test.skip(!env.mediaDir, 'set E2E_MEDIA_DIR (long.mp4) to test subtitles');

const SHOTS = process.env.E2E_SHOTS_DIR ?? '';
const origin = () => new URL(env.base).origin;

/* ---- fixtures, written by the test itself ------------------------------------------------ */

const EN = 'Hello from the English track';
const FA1 = 'سلام دوستان';
const FA2 = 'ساعت هشت شب';

const srt = (cues: [string, string, string][]) =>
	cues.map(([a, b, text], i) => `${i + 1}\r\n${a} --> ${b}\r\n${text}\r\n`).join('\r\n');

const enSrt = Buffer.from(
	srt([
		['00:00:05,000', '00:00:40,000', EN],
		['00:00:42,000', '00:00:50,000', 'Second <i>English</i> line']
	]),
	'utf8'
);

/** Windows-1256 bytes, built from the platform's own decoder table. */
function win1256(text: string): Buffer {
	const dec = new TextDecoder('windows-1256');
	const map = new Map<string, number>();
	for (let b = 0; b < 256; b++) map.set(dec.decode(Uint8Array.of(b)), b);
	return Buffer.from(
		[...text].map((ch) => {
			const b = map.get(ch);
			if (b === undefined) throw new Error(`not in windows-1256: ${ch}`);
			return b;
		})
	);
}

/**
 * A realistic Persian file: real ones run to hundreds of cues (a two-cue file is too short for
 * any statistical detection). Windows-1256 has no Persian yeh, so real files use the Arabic ي.
 */
const FA_BODY = [
	'امشب فيلم داريم',
	'همه بياييد',
	'اين يک آزمايش براي زيرنويس است',
	'من نمي‌دانم چه بگويم',
	'خيلي ممنون از شما',
	'کجا مي‌رويد؟ به خانه برگرديد',
	'اين فيلم خيلي قشنگ است',
	'فردا صبح زود بيدار شويم'
];
const ts = (s: number) =>
	`00:${String(Math.floor(s / 60)).padStart(2, '0')}:${String(s % 60).padStart(2, '0')},000`;
const faSrt = win1256(
	srt([
		['00:00:05,000', '00:00:40,000', `${FA1}\r\n${FA2}`],
		...Array.from({ length: 24 }, (_, i): [string, string, string] => [
			ts(42 + i * 3),
			ts(44 + i * 3),
			FA_BODY[i % FA_BODY.length]
		])
	])
);
const assSub = Buffer.from(
	[
		'[Script Info]',
		'ScriptType: v4.00+',
		'',
		'[V4+ Styles]',
		'Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding',
		'Style: Default,Arial,20,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,2,0,2,10,10,10,1',
		'',
		'[Events]',
		'Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text',
		'Dialogue: 0,0:00:05.00,0:00:40.00,Default,,0,0,0,,{\\i1}ASS line{\\i0}',
		''
	].join('\n'),
	'utf8'
);
const garbage = Buffer.from('this is not a subtitle file\nat all\n', 'utf8');
const deSrt = Buffer.from(srt([['00:00:05,000', '00:00:40,000', 'Hallo aus der Datei']]), 'utf8');

const srtFile = (name: string, buffer: Buffer) => ({ name, mimeType: 'text/plain', buffer });

/* ---- setup ---------------------------------------------------------------------------- */

let tmp = '';
let ctxA: BrowserContext;
let ctxB: BrowserContext;
let a: Page;
let b: Page;
let film: { id: string; name: string };
let bright: { id: string; name: string };
let roomId = '';
const wsSent: string[] = [];

type Sub = { id: string; label: string };
type R = {
	addFile(id: string, mode: string): boolean;
	addUrl(url: string, mode: string): boolean;
	pause(position?: number): void;
	seek(position: number): void;
	playback: {
		playing: boolean;
		media: { id: string; ref: string | null; subtitles: Sub[] } | null;
	};
};
const store = (p: Page) =>
	p.evaluateHandle(() => (window as unknown as { __sameframeRoom: R }).__sameframeRoom);

async function addFile(p: Page, id: string) {
	await (await store(p)).evaluate((r, x) => r.addFile(x, 'now'), id);
}
async function addUrl(p: Page, url: string) {
	await (await store(p)).evaluate((r, x) => r.addUrl(x, 'now'), url);
}
async function mediaRef(p: Page) {
	return (await store(p)).evaluate((r) => r.playback.media?.ref ?? r.playback.media?.id ?? null);
}
async function tracks(p: Page): Promise<Sub[] | null> {
	return (await store(p)).evaluate((r) => r.playback.media?.subtitles ?? null);
}

async function videoTime(p: Page) {
	return p.evaluate(
		() => document.querySelector<HTMLVideoElement>('[data-testid="video"]')!.currentTime
	);
}

/** Pauses the room at `t` and waits until both players show it. */
async function pauseAt(t: number, pages = [a, b]) {
	await (await store(a)).evaluate((r, x) => (r.playback.playing ? r.pause(x) : r.seek(x)), t);
	for (const p of pages)
		await expect.poll(() => videoTime(p), { timeout: 15_000 }).toBeCloseTo(t, 0);
}

const lines = (p: Page) => p.getByTestId('subtitle-line').allInnerTexts();

async function showBar(p: Page) {
	await p.getByTestId('player').hover({ position: { x: 40, y: 40 } });
	await expect(p.getByTestId('player-controls')).toHaveAttribute('data-visible', 'true');
}

async function openCc(p: Page) {
	await showBar(p);
	await p.getByTestId('cc-button').click();
	await expect(p.getByTestId('cc-menu')).toBeVisible();
}

async function closeCc(p: Page) {
	await p.keyboard.press('Escape');
	await expect(p.getByTestId('cc-menu')).toHaveCount(0);
	await blur(p);
}

async function pick(p: Page, name: string | RegExp) {
	await openCc(p);
	await p.getByTestId('cc-menu').getByRole('radio', { name }).click();
	await closeCc(p);
}

async function shot(p: Page, name: string) {
	if (!SHOTS) return;
	await p.waitForTimeout(400); // menus and sheets animate in
	await p.screenshot({ path: path.join(SHOTS, `${name}.png`) });
}

async function openPreview(p: Page, name: string) {
	await p.goto('/library');
	await p.getByRole('button', { name, exact: true }).first().click();
	await expect(p.getByTestId('subtitles-section')).toBeVisible();
}

test.beforeAll(async ({ browser }) => {
	// A bright test video for the light-theme legibility check (and the second film).
	const scratch = path.join(homedir(), '.cache', 'sameframe-dev');
	mkdirSync(scratch, { recursive: true });
	tmp = mkdtempSync(path.join(scratch, 'e2e-subs-'));
	const brightPath = path.join(tmp, 'bright.mp4');
	execFileSync(
		'ffmpeg',
		[
			'-v',
			'error',
			'-f',
			'lavfi',
			'-i',
			'color=c=0xf4f1e6:s=640x360:d=20,drawbox=x=60:y=40:w=200:h=120:color=0xffd27a:t=fill',
			'-f',
			'lavfi',
			'-i',
			'anullsrc=r=44100:cl=stereo',
			'-shortest',
			'-c:v',
			'libx264',
			'-pix_fmt',
			'yuv420p',
			'-c:a',
			'aac',
			'-movflags',
			'+faststart',
			brightPath
		],
		{ stdio: 'ignore' }
	);

	ctxA = await newE2EContext(browser, { width: 1280, height: 800 });
	await login(ctxA.request, env.adminUser, env.adminPass);
	await ensureUser(ctxA.request);
	ctxB = await newE2EContext(browser, { width: 1280, height: 800 });
	await login(ctxB.request, env.userName, env.userPass);
	// Bea must not be able to edit admin's films.
	const { users } = await api.get<{ users: { id: string; username: string }[] }>(
		ctxA.request,
		'/api/admin/users'
	);
	const bea = users.find((u) => u.username === env.userName)!;
	await api.patch(ctxA.request, `/api/admin/users/${bea.id}`, { canManageLibrary: false });

	film = await uploadLibraryFile(ctxA.request, path.join(env.mediaDir, 'long.mp4'));
	bright = await uploadLibraryFile(ctxA.request, brightPath);
	a = await ctxA.newPage();
	b = await ctxB.newPage();
	for (const p of [a, b])
		p.on('websocket', (ws) => ws.on('framesent', (f) => wsSent.push(String(f.payload))));
});

test.afterAll(async () => {
	await ctxA?.close();
	await ctxB?.close();
	if (tmp) rmSync(tmp, { recursive: true, force: true });
});

/* ---- library ------------------------------------------------------------------------- */

test('library: add files, preview Persian from Windows-1256, fix the encoding', async () => {
	await openPreview(a, film.name);
	const section = a.getByTestId('subtitles-section');
	await section
		.getByTestId('subs-input')
		.setInputFiles([
			srtFile('Film.en.srt', enSrt),
			srtFile('Film.fa.srt', faSrt),
			srtFile('film.ass', assSub),
			srtFile('garbage.srt', garbage)
		]);
	const uploads = section.getByTestId('subs-upload');
	await expect(uploads).toHaveCount(4);
	await expect(uploads.nth(3)).toHaveAttribute('data-state', 'error', { timeout: 30_000 });
	await expect(uploads.nth(3)).toContainText('No subtitles found in this file.');
	for (const i of [0, 1, 2]) await expect(uploads.nth(i)).toHaveAttribute('data-state', 'done');
	await expect(section.getByTestId('subs-track')).toHaveCount(3);

	// Persian reads correctly without touching the picker.
	const fa = uploads.nth(1);
	await expect(fa.getByTestId('subs-preview')).toContainText(FA1);
	await expect(fa.getByTestId('subs-encoding')).toHaveValue('windows-1256');
	await expect(uploads.nth(0).getByTestId('subs-preview')).toContainText(EN);
	await expect(uploads.nth(2).getByTestId('subs-preview')).toContainText('ASS line');
	await fa.scrollIntoViewIfNeeded();
	await shot(a, 'library-subtitles-persian');

	// A wrong encoding garbles it; the right one brings it back.
	await fa.getByTestId('subs-encoding').selectOption('windows-1252');
	await expect(fa.getByTestId('subs-preview')).not.toContainText(FA1);
	await fa.getByTestId('subs-encoding').selectOption('windows-1256');
	await expect(fa.getByTestId('subs-preview')).toContainText(FA1);

	// The list row shows a CC badge.
	await a.keyboard.press('Escape');
	await expect(a.getByTestId('cc-badge').first()).toBeVisible();
});

test('library: a user without rights sees the tracks but no editing controls', async () => {
	await openPreview(b, film.name);
	const section = b.getByTestId('subtitles-section');
	await expect(section.getByTestId('subs-track')).toHaveCount(3);
	await expect(section.getByTestId('subs-add')).toHaveCount(0);
	await expect(section.getByRole('button', { name: /Subtitle actions/ })).toHaveCount(0);
	await b.keyboard.press('Escape');
});

/* ---- room ------------------------------------------------------------------------------ */

test('room: each viewer sees their own track, nothing goes over the WebSocket', async () => {
	roomId = await createRoom(ctxA.request, 'E2E subtitles');
	await a.goto(`/room/${roomId}`);
	await b.goto(`/room/${roomId}`);
	await expect(a.getByTestId('room')).toBeVisible();
	await expect(b.getByTestId('room')).toBeVisible();
	await addFile(a, film.id);
	for (const p of [a, b])
		await expect(p.getByTestId('cc-button')).toBeAttached({ timeout: 20_000 });
	await pauseAt(10);
	wsSent.length = 0;

	await expect.poll(() => lines(a)).toEqual([]);
	await pick(a, /English/);
	await pick(b, /فارسی/);
	await expect.poll(() => lines(a)).toEqual([EN]);
	await expect.poll(() => lines(b)).toEqual([FA1, FA2]);
	const dirs = await b
		.getByTestId('subtitle-line')
		.evaluateAll((els) => els.map((e) => getComputedStyle(e).direction));
	expect(dirs).toEqual(['rtl', 'rtl']);
	await expect(a.getByTestId('cc-button')).toHaveAttribute('data-on', 'true');
	await shot(a, 'player-english-cue');
	await shot(b, 'player-persian-cue');
	expect(wsSent.filter((s) => /subtit|"cc"|track/i.test(s))).toEqual([]);
});

test('room: the offset shifts only this viewer, the size changes the font', async () => {
	await openCc(a);
	await shot(a, 'cc-menu-desktop');
	await a.getByTestId('cc-options').click();
	const later = a.getByRole('button', { name: 'Subtitles 0.1 s later' });
	for (let i = 0; i < 20; i++) await later.click();
	await expect(a.getByTestId('cc-offset')).toHaveText('+2.0 s');
	await shot(a, 'cc-options');
	await closeCc(a);
	await pauseAt(6);
	// A: 6 − 2 = 4 s, before the cue; B unaffected.
	await expect.poll(() => lines(a)).toEqual([]);
	await expect.poll(() => lines(b)).toEqual([FA1, FA2]);
	await pauseAt(8);
	await expect.poll(() => lines(a)).toEqual([EN]);

	const size = () =>
		a
			.getByTestId('subtitle-line')
			.first()
			.evaluate((e) => parseFloat(getComputedStyle(e).fontSize));
	const m = await size();
	await openCc(a);
	await a.getByTestId('cc-options').click();
	await a.getByRole('radio', { name: 'XL', exact: true }).click();
	await a.getByRole('button', { name: 'Reset' }).click();
	await closeCc(a);
	expect(await size()).toBeGreaterThan(m * 1.3);
	await openCc(a);
	await a.getByTestId('cc-options').click();
	await a.getByRole('radio', { name: 'M', exact: true }).click();
	await closeCc(a);
});

test('room: a track added from the CC menu appears live; deleting the active one turns it off', async () => {
	await pauseAt(10);
	await openCc(b);
	await expect(b.getByTestId('cc-add')).toHaveCount(0);
	await closeCc(b);

	await openCc(a);
	await a.getByTestId('cc-add-input').setInputFiles(srtFile('extra.de.srt', deSrt));
	await expect(a.getByTestId('cc-menu').getByRole('radio', { name: /Deutsch/ })).toHaveAttribute(
		'aria-checked',
		'true',
		{ timeout: 20_000 }
	);
	await closeCc(a);
	await expect.poll(() => lines(a)).toEqual(['Hallo aus der Datei']);

	await openCc(b);
	await expect(b.getByTestId('cc-menu').getByRole('radio', { name: /Deutsch/ })).toBeVisible();
	await b
		.getByTestId('cc-menu')
		.getByRole('radio', { name: /Deutsch/ })
		.click();
	await closeCc(b);
	await expect.poll(() => lines(b)).toEqual(['Hallo aus der Datei']);
	const de = (await tracks(b))!.find((s) => s.label === 'German')!.id;
	const res = await ctxA.request.delete(`/api/subtitles/${de}`, { headers: { Origin: origin() } });
	expect(res.status()).toBe(204);
	await expect.poll(() => lines(b)).toEqual([]);
	await expect(b.getByTestId('cc-button')).not.toHaveAttribute('data-on', 'true');
	await pick(b, /فارسی/);
});

test('room: the choice survives a reload; the preferred language picks a second film', async () => {
	await b.reload();
	await expect(b.getByTestId('cc-button')).toHaveAttribute('data-on', 'true', { timeout: 20_000 });
	await expect.poll(() => lines(b)).toEqual([FA1, FA2]);

	// A Persian track on the second film is chosen for B by language, English A has nothing.
	const up = await ctxA.request.post(
		`/api/files/${bright.id}/subtitles?filename=${encodeURIComponent('bright.fa.srt')}`,
		{ data: faSrt, headers: { Origin: origin(), 'Content-Type': 'application/octet-stream' } }
	);
	expect(up.status()).toBe(201);
	await addFile(a, bright.id);
	await expect.poll(() => mediaRef(b), { timeout: 20_000 }).toBe(bright.id);
	await expect
		.poll(() => b.getByTestId('cc-button').getAttribute('data-on'), { timeout: 20_000 })
		.toBe('true');
	await pauseAt(10);
	await expect.poll(() => lines(b)).toEqual([FA1, FA2]);
	await expect.poll(() => lines(a)).toEqual([]);

	// Light theme, a cue over a bright frame.
	await pick(a, /فارسی/);
	await a.evaluate(() => localStorage.setItem('sameframe.theme', 'light'));
	await a.reload();
	await expect.poll(() => lines(a), { timeout: 20_000 }).toEqual([FA1, FA2]);
	await a.mouse.move(5, 5);
	await a.waitForTimeout(500);
	await shot(a, 'light-bright-frame');
});

test('room: a file from this device for a direct link, not uploaded', async () => {
	const posts: string[] = [];
	a.on('request', (r) => {
		if (r.method() === 'POST' && r.url().includes('/subtitles')) posts.push(r.url());
	});
	await addUrl(a, `${env.media}/long.mp4`);
	await expect.poll(async () => (await tracks(a))?.length ?? -1).toBe(0);
	await expect.poll(() => mediaRef(b)).not.toBe(bright.id);
	await pauseAt(10);
	await openCc(a);
	await a.getByTestId('cc-local-input').setInputFiles(srtFile('local.srt', faSrt));
	// An English browser and no other tracks: Windows-1252 first, the viewer fixes it.
	await expect(a.getByTestId('cc-local-encoding')).toHaveValue('windows-1252');
	await a.getByTestId('cc-local-encoding').selectOption('windows-1256');
	await closeCc(a);
	await expect.poll(() => lines(a)).toEqual([FA1, FA2]);
	await expect.poll(() => lines(b)).toEqual([]);
	expect(posts).toEqual([]);
});

test('room: the CC menu works in fullscreen and in the fill-window fallback', async () => {
	await showBar(a);
	await a.getByTestId('player-controls').getByRole('button', { name: 'Full screen' }).click();
	await expect.poll(() => a.evaluate(() => !!document.fullscreenElement)).toBe(true);
	await a.getByTestId('cc-button').click();
	expect(
		await a.evaluate(() =>
			document.fullscreenElement!.contains(document.querySelector('[data-testid="cc-menu"]'))
		)
	).toBe(true);
	await a.getByTestId('cc-menu').getByRole('radio', { name: 'Off' }).click();
	await expect.poll(() => lines(a)).toEqual([]);
	await a.keyboard.press('Escape');
	await a.evaluate(() => document.exitFullscreen());
	await expect.poll(() => a.evaluate(() => !!document.fullscreenElement)).toBe(false);

	await a.evaluate(() => {
		Element.prototype.requestFullscreen = () => Promise.reject(new Error('refused'));
	});
	await showBar(a);
	await a.getByTestId('player-controls').getByRole('button', { name: 'Full screen' }).click();
	await expect(a.getByTestId('player')).toHaveAttribute('data-fill', 'true');
	await a.getByTestId('cc-button').click();
	const menu = a.getByTestId('cc-menu');
	await expect(menu).toBeVisible();
	expect(
		await a.evaluate(() =>
			document
				.querySelector('[data-testid="player"]')!
				.contains(document.querySelector('[data-testid="cc-menu"]'))
		)
	).toBe(true);
	await a.keyboard.press('Escape');
	await expect(menu).toHaveCount(0);
	await a.keyboard.press('Escape');
	await expect(a.getByTestId('player')).not.toHaveAttribute('data-fill', 'true');
	// `c` brings back the last one (the local file).
	await blur(a);
	await a.keyboard.press('c');
	await expect.poll(() => lines(a)).toEqual([FA1, FA2]);
});

test('room: phone — the CC menu is a sheet, XL text fits', async ({ browser }) => {
	const ctx = await newE2EContext(browser, { width: 390, height: 844 });
	await login(ctx.request, env.adminUser, env.adminPass);
	const p = await ctx.newPage();
	await p.goto(`/room/${roomId}`);
	await expect(p.getByTestId('room')).toBeVisible();
	await addFile(a, film.id);
	await expect(p.getByTestId('cc-button')).toBeAttached({ timeout: 20_000 });
	await pauseAt(10, [a, b, p]);
	await p.getByTestId('cc-button').click();
	await expect(p.getByRole('dialog', { name: 'Subtitles' })).toBeVisible();
	await p.getByTestId('cc-menu').getByRole('radio', { name: /فارسی/ }).click();
	await shot(p, 'cc-sheet-phone');
	await p.getByTestId('cc-options').click();
	await p.getByRole('radio', { name: 'XL', exact: true }).click();
	await p.keyboard.press('Escape');
	await expect.poll(() => lines(p)).toEqual([FA1, FA2]);
	const box = await p.getByTestId('player').boundingBox();
	const cue = await p.locator('.sub-block').boundingBox();
	expect(cue!.x).toBeGreaterThanOrEqual(box!.x);
	expect(cue!.x + cue!.width).toBeLessThanOrEqual(box!.x + box!.width + 1);
	await p.waitForTimeout(3000);
	await shot(p, 'phone-xl');
	await ctx.close();
});
