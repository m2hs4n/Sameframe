/**
 * Library / downloads against a REAL Sameframe server binary (no mocks).
 *
 *   SAMEFRAME_BIN=/path/to/sameframe-server MEDIA_DIR=/dir node scripts/library-real.ts
 *
 * MEDIA_DIR must hold clip.mp4, clip.mkv, song.mp3, notes.bin (not media) and big.mp4
 * (≥ 200 MB). Starts the server on :18082 with a temporary data dir (removed afterwards)
 * and Vite on :5175, signs in as admin / changeme123 and drives the UI.
 */
import { spawn, type ChildProcess } from 'node:child_process';
import { mkdtemp, mkdir, rm } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { chromium, type Browser, type Page } from '@playwright/test';

const API = 'http://127.0.0.1:18082';
const BASE = 'http://127.0.0.1:5175';
const BIN = process.env.SAMEFRAME_BIN ?? '';
const MEDIA = process.env.MEDIA_DIR ?? '';
const OUT = path.resolve(process.env.SHOTS_DIR ?? '.screenshots/real');
const TMP = process.env.TMP_DIR ?? os.tmpdir();
const media = (f: string) => path.join(MEDIA, f);
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

const procs: ChildProcess[] = [];
function start(cmd: string, args: string[], env: Record<string, string>) {
	const p = spawn(cmd, args, { env: { ...process.env, ...env }, stdio: 'ignore', detached: true });
	procs.push(p);
}
function stopAll() {
	for (const p of procs) {
		try {
			if (p.pid) process.kill(-p.pid, 'SIGTERM');
		} catch {
			/* gone */
		}
	}
}
async function waitFor(url: string, ms = 60_000) {
	const t0 = Date.now();
	while (Date.now() - t0 < ms) {
		try {
			if ((await fetch(url)).status < 500) return;
		} catch {
			/* not yet */
		}
		await sleep(300);
	}
	throw new Error(`${url} did not come up`);
}

let failures = 0;
function check(ok: unknown, label: string) {
	console.log(`  ${ok ? '✓' : '✗'} ${label}`);
	if (!ok) failures++;
}

type Listing = {
	folders: { id: string; name: string }[];
	files: {
		id: string;
		name: string;
		status: string;
		size: number;
		error: string | null;
		compat: string;
	}[];
};

async function api<T>(page: Page, method: string, p: string, body?: unknown): Promise<T> {
	const res = await page.request.fetch(`${BASE}/api${p}`, {
		method,
		headers: { Origin: BASE, 'Content-Type': 'application/json' },
		data: body === undefined ? undefined : JSON.stringify(body)
	});
	const text = await res.text();
	return (text ? JSON.parse(text) : undefined) as T;
}

async function run(browser: Browser) {
	const context = await browser.newContext({
		viewport: { width: 1440, height: 900 },
		reducedMotion: 'reduce'
	});
	await context.addInitScript(() =>
		localStorage.setItem('sameframe.library.view', JSON.stringify('list'))
	);
	const page = await context.newPage();
	const errors: string[] = [];
	page.on('pageerror', (e) => errors.push(e.message));
	page.on('dialog', (d) => void d.accept());
	const shot = (name: string) => page.screenshot({ path: path.join(OUT, `real-${name}.png`) });

	console.log('\n▶ sign in, create a folder');
	await page.goto(`${BASE}/login?next=/library`);
	await page.getByLabel('Username').fill('admin');
	await page.getByLabel('Password', { exact: true }).fill('changeme123');
	await page.getByRole('button', { name: 'Sign in' }).click();
	await page.waitForURL(/\/library$/);
	await page.getByRole('button', { name: 'New folder' }).first().click();
	await page.getByRole('dialog').getByLabel('Name').fill('Real test');
	await page.getByRole('button', { name: 'Create folder' }).click();
	await page.getByRole('link', { name: 'Real test' }).click();
	await page.waitForURL(/\/library\/.+/);
	const folderId = page.url().split('/').pop()!;
	check(folderId.length > 5, `folder created and opened (${folderId})`);

	// A second tab watches the same folder for SSE live updates.
	const watcher = await context.newPage();
	await watcher.goto(page.url(), { waitUntil: 'networkidle' });

	console.log('\n▶ upload MP4, MKV, MP3 and a non-media file');
	await page
		.locator('input[type=file][multiple]')
		.setInputFiles([media('clip.mp4'), media('clip.mkv'), media('song.mp3'), media('notes.bin')]);
	const tray = page.getByRole('region', { name: 'Uploads' });
	await tray.getByText(/4 uploads complete/).waitFor({ timeout: 60_000 });
	check(true, 'tray: 4 uploads complete');
	const settled = async () => {
		for (let i = 0; i < 60; i++) {
			const l = await api<Listing>(page, 'GET', `/library?folder=${folderId}`);
			if (l.files.length >= 4 && l.files.every((f) => f.status !== 'processing')) return l;
			await sleep(1000);
		}
		return api<Listing>(page, 'GET', `/library?folder=${folderId}`);
	};
	const l1 = await settled();
	console.log('   ', l1.files.map((f) => `${f.name}:${f.status}`).join(', '));
	const bad = l1.files.find((f) => f.name.startsWith('notes'));
	check(bad?.status === 'failed', `non-media → failed (“${bad?.error}”)`);
	check(l1.files.filter((f) => f.status === 'ready').length === 3, 'MP4, MKV and MP3 → ready');
	await sleep(1500);
	const table = page.locator('table');
	check(!(await table.getByText('Processing…').count()), 'UI: no "Processing…" left (SSE)');
	check(
		await table.getByRole('row', { name: /notes/ }).getByText('Failed').first().isVisible(),
		'UI: Failed badge on the non-media file'
	);
	check(
		!(await watcher.locator('table').getByText('Processing…').count()) &&
			(await watcher.locator('table tbody tr').count()) === 4,
		'second tab got all four files live'
	);
	await shot('after-uploads');

	console.log('\n▶ ≥ 200 MB upload: pause / resume, then reload mid-way and resume');
	const cdp = await context.newCDPSession(page);
	await cdp.send('Network.enable');
	await cdp.send('Network.emulateNetworkConditions', {
		offline: false,
		latency: 0,
		downloadThroughput: -1,
		uploadThroughput: 25 * 1024 * 1024
	});
	await page.locator('input[type=file][multiple]').setInputFiles([media('big.mp4')]);
	await tray.getByText(/MB\/s/).first().waitFor({ timeout: 15_000 });
	await sleep(1500);
	await tray.getByRole('button', { name: 'Pause big.mp4' }).click();
	await tray.getByText(/^Paused/).waitFor();
	await shot('big-paused');
	const pausedAt = await tray.getByText(/^Paused/).textContent();
	check(true, `paused: ${pausedAt}`);
	await sleep(1000);
	await tray.getByRole('button', { name: 'Resume big.mp4' }).click();
	await sleep(3000);
	const uploadsBefore = await page.evaluate(() =>
		Object.entries(localStorage)
			.filter(([k]) => k.startsWith('sameframe.uploads.'))
			.map(([, v]) => String(v))
			.join('')
	);
	const uploadId = /"uploadId":"([^"]+)"/.exec(uploadsBefore)?.[1];
	check(!!uploadId, 'session remembered for reload-resume');
	await page.reload({ waitUntil: 'networkidle' });
	await tray.getByText(/interrupted/).waitFor({ timeout: 10_000 });
	const server = await api<{ upload: { received: number; size: number } }>(
		page,
		'GET',
		`/uploads/${uploadId}`
	);
	check(
		server.upload.received > 0 && server.upload.received < server.upload.size,
		`server holds ${(server.upload.received / 1048576).toFixed(1)} of ${(server.upload.size / 1048576).toFixed(1)} MB`
	);
	await shot('big-interrupted');
	const cdp2 = await context.newCDPSession(page);
	await cdp2.send('Network.enable');
	await cdp2.send('Network.emulateNetworkConditions', {
		offline: false,
		latency: 0,
		downloadThroughput: -1,
		uploadThroughput: 60 * 1024 * 1024
	});
	const chooser = page.waitForEvent('filechooser');
	await tray.getByRole('button', { name: 'Resume…' }).click();
	await (await chooser).setFiles(media('big.mp4'));
	await tray.getByText(/1 upload complete/).waitFor({ timeout: 120_000 });
	check(true, 'big upload completed after reload-resume');
	const l2 = await settled();
	const big = l2.files.find((f) => f.name === 'big.mp4');
	check(
		big?.size === 234_042_013 || (big?.size ?? 0) > 200 * 1024 * 1024,
		`big.mp4 in library (${big?.size} bytes, ${big?.status})`
	);

	console.log('\n▶ preview with Range');
	const clip =
		l2.files.find((f) => f.name.startsWith('big') && f.status === 'ready') ?? l2.files[0];
	await page.reload({ waitUntil: 'networkidle' });
	await page.getByRole('button', { name: clip.name, exact: true }).first().click();
	const video = page.getByRole('dialog').locator('video');
	await video.waitFor();
	await page.waitForFunction(
		() => (document.querySelector<HTMLVideoElement>('[role=dialog] video')?.readyState ?? 0) >= 1,
		null,
		{ timeout: 15_000 }
	);
	const seeked = await video.evaluate(
		(v: HTMLVideoElement) =>
			new Promise<number>((resolve) => {
				v.muted = true;
				v.addEventListener('seeked', () => resolve(v.currentTime), { once: true });
				v.currentTime = Math.max(0, v.duration - 3);
			})
	);
	check(seeked > 10, `seeked near the end (${seeked.toFixed(1)} s)`);
	const ranged = await page.request.get(`${BASE}/api/files/${clip.id}/stream`, {
		headers: { Range: 'bytes=1000-1999' }
	});
	check(
		ranged.status() === 206 && (await ranged.body()).length === 1000,
		'stream answers Range with 206'
	);
	await shot('preview');
	await page.keyboard.press('Escape');

	console.log('\n▶ folder operations (rename, sub-folder, move, delete) with live updates');
	await page.getByRole('button', { name: 'New folder' }).first().click();
	await page.getByRole('dialog').getByLabel('Name').fill('Sub');
	await page.getByRole('button', { name: 'Create folder' }).click();
	await watcher.getByRole('link', { name: 'Sub' }).waitFor({ timeout: 5000 });
	check(true, 'other tab sees the new folder live');
	await page.getByRole('button', { name: 'Options for Sub' }).click();
	await page.getByRole('menuitem', { name: 'Rename' }).click();
	await page.getByRole('dialog').getByLabel('Name').fill('Sub renamed');
	await page.getByRole('button', { name: 'Rename', exact: true }).click();
	await watcher.getByRole('link', { name: 'Sub renamed' }).waitFor({ timeout: 5000 });
	check(true, 'rename propagates');
	await page.getByRole('button', { name: 'Options for song.mp3' }).click();
	await page.getByRole('menuitem', { name: 'Move…' }).click();
	await page.getByRole('dialog').getByRole('button', { name: 'Expand Real test' }).click();
	await page.getByRole('dialog').getByRole('treeitem', { name: 'Sub renamed' }).click();
	await page.getByRole('button', { name: 'Move here' }).click();
	await page.getByRole('row', { name: /song\.mp3/ }).waitFor({ state: 'detached' });
	await watcher
		.locator('table')
		.getByText('song.mp3')
		.waitFor({ state: 'detached', timeout: 5000 });
	check(true, 'move removes the file here and in the other tab');
	await page.getByRole('button', { name: 'Options for Sub renamed' }).click();
	await page.getByRole('menuitem', { name: 'Delete' }).click();
	await page.getByRole('dialog').getByRole('button', { name: 'Delete', exact: true }).click();
	await watcher
		.getByRole('link', { name: 'Sub renamed' })
		.waitFor({ state: 'detached', timeout: 5000 });
	check(true, 'delete propagates');

	console.log('\n▶ watch in room');
	const room = await api<{ room: { id: string } }>(page, 'POST', '/rooms', { name: 'Real room' });
	const target = l2.files.find((f) => f.name === 'clip.mp4' && f.status === 'ready') ?? clip;
	await page
		.getByRole('button', { name: `Options for ${target.name}` })
		.first()
		.click();
	await page.getByRole('menuitem', { name: 'Watch in room…' }).click();
	await page
		.getByRole('dialog')
		.getByRole('button', { name: /Real room/ })
		.click();
	await page.waitForURL(new RegExp(`/room/${room.room.id}`), { timeout: 15_000 });
	await sleep(1500);
	const rooms = await api<{ mine: { id: string; nowPlaying: { title: string } | null }[] }>(
		page,
		'GET',
		'/rooms'
	);
	const np = rooms.mine.find((r) => r.id === room.room.id)?.nowPlaying;
	check(!!np, `room now plays “${np?.title}”`);
	await shot('room');

	console.log('\n▶ downloads without yt-dlp');
	await page.goto(`${BASE}/downloads`, { waitUntil: 'networkidle' });
	await page
		.getByRole('textbox', { name: 'Video link' })
		.fill('https://www.youtube.com/watch?v=aqz-KE-bpKQ');
	await page
		.getByText('yt-dlp is not installed on this server.')
		.first()
		.waitFor({ timeout: 10_000 });
	check(true, 'probe shows “yt-dlp is not installed on this server.”');
	await page.getByRole('button', { name: 'Download' }).click();
	await sleep(800);
	await shot('downloads-no-ytdlp');
	check(errors.length === 0, `no page errors (${errors.join(' | ')})`);
	await context.close();
}

async function main() {
	if (!BIN || !MEDIA) throw new Error('Set SAMEFRAME_BIN and MEDIA_DIR');
	await mkdir(OUT, { recursive: true });
	const data = await mkdtemp(path.join(TMP, 'sameframe-data-'));
	start(BIN, [], {
		SAMEFRAME_MODE: 'private',
		SAMEFRAME_BIND: '127.0.0.1:18082',
		SAMEFRAME_DATA_DIR: data,
		SAMEFRAME_ADMIN_PASSWORD: 'changeme123'
	});
	start(
		'npx',
		['vite', 'dev', '--host', '127.0.0.1', '--port', '5175', '--strictPort', '--bypass-lock'],
		{
			SAMEFRAME_API: API
		}
	);
	let browser: Browser | null = null;
	try {
		await waitFor(`${API}/api/health`);
		await waitFor(BASE);
		browser = await chromium.launch({
			channel: 'chrome',
			args: ['--disable-gpu', '--disable-dev-shm-usage']
		});
		await run(browser);
	} finally {
		await browser?.close();
		stopAll();
		await sleep(500);
		await rm(data, { recursive: true, force: true });
	}
	console.log(failures ? `\n${failures} check(s) FAILED` : '\nall checks passed');
	process.exitCode = failures ? 1 : 0;
}

await main();
