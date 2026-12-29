/**
 * Drives the real library / downloads UI against the mock server (scripts/mock-server.ts):
 * functional flows with assertions, then screenshots of every state at 360×740, 820×1180
 * and 1440×900 in dark and light.
 *
 *   node scripts/library-e2e.ts                 # flows + screenshots
 *   node scripts/library-e2e.ts flows           # only the functional flows
 *   node scripts/library-e2e.ts shots grid      # only screenshots whose name contains "grid"
 *   SHOTS_DIR=/tmp/shots MOCK_MEDIA=/dir/with/sample.mp4+sample.mp3 node scripts/library-e2e.ts
 *
 * Starts the mock on :18082 and Vite on :5175. Uses an installed Google Chrome.
 */
import { spawn, type ChildProcess } from 'node:child_process';
import { mkdir } from 'node:fs/promises';
import path from 'node:path';
import { chromium, type Browser, type BrowserContext, type Page } from '@playwright/test';

const MOCK = 'http://127.0.0.1:18082';
const BASE = 'http://127.0.0.1:5175';
const OUT = path.resolve(process.env.SHOTS_DIR ?? '.screenshots/library');
const MEDIA = process.env.MOCK_MEDIA ?? '/tmp';
const [mode = 'all', ...filters] = process.argv.slice(2);

type Viewport = { name: string; width: number; height: number };
const VIEWPORTS: Viewport[] = [
	{ name: 'phone', width: 360, height: 740 },
	{ name: 'tablet', width: 820, height: 1180 },
	{ name: 'desktop', width: 1440, height: 900 }
];
const THEMES = ['dark', 'light'] as const;
type Theme = (typeof THEMES)[number];

/* ------------------------------------------------------------------ plumbing --------- */

const procs: ChildProcess[] = [];
function start(cmd: string, args: string[], env: Record<string, string>) {
	const p = spawn(cmd, args, { env: { ...process.env, ...env }, stdio: 'ignore', detached: true });
	procs.push(p);
	return p;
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
process.on('SIGINT', () => {
	stopAll();
	process.exit(130);
});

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

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

async function ctl(p: string, body: unknown = {}) {
	const res = await fetch(`${MOCK}/__mock/${p}`, {
		method: 'POST',
		headers: { 'Content-Type': 'application/json' },
		body: JSON.stringify(body)
	});
	if (!res.ok) throw new Error(`control ${p} → ${res.status}`);
}

type MockState = {
	uploads: { id: string; received: number; size: number }[];
	log: string[];
	files: { id: string; name: string; folderId: string | null; status: string }[];
	folders: { id: string; name: string; parentId: string | null }[];
	jobs: { id: string; status: string }[];
};
async function state(): Promise<MockState> {
	return (await (await fetch(`${MOCK}/__mock/state`)).json()) as MockState;
}

let failures = 0;
/** Console errors that aren't the browser logging an expected failed request. */
const real = (errors: string[]) => errors.filter((e) => !/Failed to load resource/.test(e));
function check(ok: unknown, label: string) {
	if (ok) console.log(`  ✓ ${label}`);
	else {
		failures++;
		console.log(`  ✗ ${label}`);
	}
}

const THUMB = (a: string, b: string) =>
	`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 180"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient></defs><rect width="320" height="180" fill="url(#g)"/><circle cx="90" cy="60" r="30" fill="#fff" fill-opacity=".25"/></svg>`;

/** WS frames the fake room received (`queue.add` …). */
const wsLog: string[] = [];

async function newPage(
	browser: Browser,
	vp: Viewport,
	theme: Theme,
	init: { view?: 'grid' | 'list' } = {}
): Promise<{ page: Page; context: BrowserContext; errors: string[] }> {
	const context = await browser.newContext({
		viewport: { width: vp.width, height: vp.height },
		deviceScaleFactor: 1,
		hasTouch: vp.name === 'phone',
		isMobile: vp.name === 'phone',
		reducedMotion: 'reduce'
	});
	await context.addInitScript(
		([t, v]) => {
			localStorage.setItem('sameframe.theme', t);
			if (v) localStorage.setItem('sameframe.library.view', JSON.stringify(v));
		},
		[theme, init.view ?? ''] as const
	);
	const page = await context.newPage();
	const errors: string[] = [];
	page.on('pageerror', (e) => {
		errors.push(e.message);
		console.log(`    [pageerror] ${e.message.split('\n')[0]}`);
	});
	page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
	await page.route(
		(u) => u.pathname.startsWith('/thumbs/'),
		(route) =>
			route.fulfill({
				contentType: 'image/svg+xml',
				body: route.request().url().includes('vimeo')
					? THUMB('#3e63dd', '#101d46')
					: THUMB('#e5484d', '#3e1212')
			})
	);
	await page.routeWebSocket(/\/api\/rooms\/[^/]+\/ws$/, (ws) => {
		const id = ws.url().split('/').at(-2)!;
		const busy = id === 'f1watchpty';
		ws.send(
			JSON.stringify({
				t: 'hello',
				self: {
					userId: 'u_admin',
					role: 'owner',
					isAdmin: true,
					perms: { control: true, queue: true, chat: true, call: true }
				},
				room: {
					id,
					name: 'Movie night',
					ownerId: 'u_admin',
					settings: {
						listed: true,
						locked: false,
						defaultControl: true,
						defaultQueue: true,
						defaultChat: true,
						defaultCall: true,
						autoplayNext: true,
						guestAccess: false
					}
				},
				members: [],
				playback: {
					media: busy
						? {
								id: 'm1',
								source: 'youtube',
								kind: 'video',
								url: 'https://www.youtube.com/watch?v=x',
								ref: 'x',
								title: 'Monaco GP highlights',
								thumbnail: null,
								duration: 600,
								addedBy: { id: 'u_sam', name: 'Sam', avatarColor: '#46a758' },
								addedAt: Date.now()
							}
						: null,
					playing: busy,
					position: 12,
					rate: 1,
					at: Date.now(),
					seq: 3
				},
				queue: [],
				chat: [],
				bans: [],
				now: Date.now()
			})
		);
		ws.onMessage((m) => {
			const text = String(m);
			if (text.includes('queue.add')) {
				wsLog.push(`${id} ${text}`);
				ws.send(JSON.stringify({ t: 'queue', queue: [] }));
			}
		});
	});
	return { page, context, errors };
}

const phoneLike = (page: Page) => page.viewportSize()!.width < 640;

/** Opens a ⋯ menu and picks an item (dropdown on desktop, action sheet on phones). */
async function menuPick(page: Page, menuLabel: string | RegExp, item: string) {
	await page.getByRole('button', { name: menuLabel }).first().click();
	await sleep(250);
	await page
		.getByRole(phoneLike(page) ? 'button' : 'menuitem', { name: item, exact: true })
		.click();
}

function bytes(n: number, fill = 7) {
	return Buffer.alloc(n, fill);
}

/* ------------------------------------------------------------------ flows ------------ */

async function flows(browser: Browser) {
	const vp = VIEWPORTS[2];
	const shot = (page: Page, name: string) =>
		page.screenshot({ path: path.join(OUT, `flow-${name}.png`) });

	console.log('\n▶ uploads: parallelism, pause/resume, drop + offline recovery, conflict, cancel');
	await ctl('reset');
	await ctl('throttle', { bps: 3 * 1024 * 1024 });
	{
		const { page, context, errors } = await newPage(browser, vp, 'dark', { view: 'list' });
		await page.goto(`${BASE}/library`, { waitUntil: 'networkidle' });
		const MB = 1024 * 1024;
		await page.locator('input[type=file][multiple]').setInputFiles([
			{ name: 'Holiday 2024.mp4', mimeType: 'video/mp4', buffer: bytes(9 * MB) },
			{ name: 'Concert.mkv', mimeType: 'video/x-matroska', buffer: bytes(7 * MB) },
			{ name: 'Podcast episode 12.mp3', mimeType: 'audio/mpeg', buffer: bytes(5 * MB) },
			{ name: 'notes.txt', mimeType: 'text/plain', buffer: bytes(1 * MB) },
			{ name: 'Wedding (raw camera file).mov', mimeType: 'video/quicktime', buffer: bytes(24 * MB) }
		]);
		const tray = page.getByRole('region', { name: 'Uploads' });
		await tray.waitFor();
		check(await tray.getByText('Uploading 5 files').isVisible(), 'tray shows "Uploading 5 files"');
		await sleep(900);
		const waiting = await tray.getByText('Waiting…').count();
		check(waiting === 2, `3 files upload in parallel, 2 wait (waiting=${waiting})`);
		check(await tray.getByText(/MB\/s/).first().isVisible(), 'rows show speed');
		await shot(page, 'upload-progress');

		// Pause / resume the first file.
		await tray.getByRole('button', { name: 'Pause Holiday 2024.mp4' }).click();
		await sleep(300);
		check(
			await tray
				.getByRole('listitem', { name: 'Holiday 2024.mp4' })
				.getByText(/^Paused/)
				.isVisible(),
			'pause shows "Paused"'
		);
		await sleep(700);
		check((await tray.getByText('Waiting…').count()) <= 1, 'a waiting file takes the free slot');
		await shot(page, 'upload-paused');
		await tray.getByRole('button', { name: 'Resume Holiday 2024.mp4' }).click();

		// A dropped connection mid-chunk → automatic retry from the server's offset.
		await ctl('faults', { chunk: [{ kind: 'drop', keep: 300_000 }] });
		await tray
			.getByText(/Retrying in \d+ s/)
			.first()
			.waitFor({ timeout: 15_000 });
		check(true, 'dropped chunk shows "Retrying in N s"');
		await shot(page, 'upload-retrying');
		await tray
			.getByText(/Retrying/)
			.first()
			.waitFor({ state: 'detached', timeout: 15_000 });
		check(true, 'resumed after the drop');

		// Offline for a few seconds.
		await context.setOffline(true);
		await tray
			.getByText(/Connection lost/)
			.first()
			.waitFor({ timeout: 10_000 });
		check(true, 'offline shows "Connection lost"');
		await sleep(2500);
		await context.setOffline(false);
		await tray
			.getByText(/Connection lost/)
			.first()
			.waitFor({ state: 'detached', timeout: 20_000 });
		check(true, 'comes back after going online');

		// The server loses a tail → 409 with Upload-Offset → continues.
		await ctl('faults', { chunk: [{ kind: 'conflict' }] });
		await sleep(1500);

		// Cancel the .mov.
		await tray
			.getByRole('button', { name: 'Cancel upload of Wedding (raw camera file).mov' })
			.click();
		await sleep(400);
		check(
			!(await tray.getByRole('listitem', { name: 'Wedding (raw camera file).mov' }).count()),
			'cancel removes the row'
		);

		await tray.getByText(/uploads? complete|uploaded, \d+ failed/).waitFor({ timeout: 60_000 });
		const st = await state();
		check(
			st.log.some((l) => l.startsWith('DELETE /uploads/')),
			'cancel deletes the server session'
		);
		check(
			st.log.some((l) => /^GET \/uploads\//.test(l)),
			'client asked the server for its offset'
		);
		const done = ['Holiday 2024.mp4', 'Concert.mkv', 'Podcast episode 12.mp3', 'notes.txt'];
		for (const n of done) {
			check(
				st.files.some((f) => f.name === n),
				`"${n}" reached the library`
			);
		}
		const sizesOk = st.files.filter((f) => done.includes(f.name)).length === 4;
		check(sizesOk, 'all four uploads completed');
		await sleep(3000); // processing → ready / failed over SSE
		const table = page.locator('table');
		check(
			await table
				.getByRole('row', { name: /notes\.txt/ })
				.getByText('Failed')
				.first()
				.isVisible(),
			'non-media file ends up Failed (live via SSE)'
		);
		check(
			!(await table
				.getByRole('row', { name: /Holiday 2024/ })
				.getByText('Processing…')
				.count()),
			'Processing… flips to ready without reload'
		);
		await shot(page, 'upload-done');
		check(real(errors).length === 0, `no console errors (${real(errors).join(' | ')})`);
		await context.close();
	}

	console.log('\n▶ uploads: reload in the middle, then resume');
	await ctl('reset');
	await ctl('throttle', { bps: 2 * 1024 * 1024 });
	{
		const { page, context } = await newPage(browser, vp, 'dark', { view: 'list' });
		await page.goto(`${BASE}/library`, { waitUntil: 'networkidle' });
		const big = {
			name: 'Long movie.mp4',
			mimeType: 'video/mp4',
			buffer: bytes(14 * 1024 * 1024, 3)
		};
		await page.locator('input[type=file][multiple]').setInputFiles([big]);
		await sleep(3500);
		page.on('dialog', (d) => void d.accept());
		await page.reload({ waitUntil: 'networkidle' });
		const tray = page.getByRole('region', { name: 'Uploads' });
		await tray.getByText(/interrupted/).waitFor({ timeout: 10_000 });
		const st0 = await state();
		const before = st0.uploads[0]?.received ?? 0;
		check(before > 0, `server kept ${before} bytes`);
		await shot(page, 'upload-interrupted');
		const chooser = page.waitForEvent('filechooser');
		await tray.getByRole('button', { name: 'Resume…' }).click();
		await (await chooser).setFiles([big]);
		await tray.getByText(/1 upload complete/).waitFor({ timeout: 30_000 });
		const st = await state();
		const patches = st.log.filter((l) => l.startsWith('PATCH /uploads/'));
		check(
			patches.some((l) => Number(/offset=(\d+)/.exec(l)?.[1]) === before),
			'resumed at the server offset after reload'
		);
		await context.close();
	}
	await ctl('throttle', { bps: 0 });

	console.log(
		'\n▶ folders: create (dup 409), rename, move (not into itself), delete; bulk; search'
	);
	await ctl('reset');
	{
		const { page, context, errors } = await newPage(browser, vp, 'dark', { view: 'list' });
		await page.goto(`${BASE}/library`, { waitUntil: 'networkidle' });
		await page.getByRole('button', { name: 'New folder' }).first().click();
		await page.getByRole('dialog').getByLabel('Name').fill('Movies');
		await page.getByRole('button', { name: 'Create folder' }).click();
		await page.getByText(/already exists/).waitFor();
		check(true, 'duplicate folder name shows the server error inline');
		await shot(page, 'new-folder-dup');
		await page.getByRole('dialog').getByLabel('Name').fill('Test folder');
		await page.getByRole('button', { name: 'Create folder' }).click();
		await page.getByRole('link', { name: 'Test folder' }).waitFor();
		check(true, 'folder created');
		await menuPick(page, 'Options for Test folder', 'Rename');
		await page.getByRole('dialog').getByLabel('Name').fill('Renamed folder');
		await page.getByRole('button', { name: 'Rename', exact: true }).click();
		await page.getByRole('link', { name: 'Renamed folder' }).waitFor();
		check(true, 'folder renamed');
		await menuPick(page, 'Options for Movies', 'Move…');
		const dlg = page.getByRole('dialog');
		const self = dlg.getByRole('treeitem', { name: 'Movies' });
		check(
			(await self.getAttribute('aria-disabled')) === 'true',
			'a folder can’t be moved into itself'
		);
		await page.keyboard.press('Escape');
		await menuPick(page, 'Options for Renamed folder', 'Move…');
		await page.getByRole('dialog').getByRole('treeitem', { name: 'Movies' }).click();
		await shot(page, 'move-picker');
		await page.getByRole('button', { name: 'Move here' }).click();
		await page.getByRole('link', { name: 'Renamed folder' }).waitFor({ state: 'detached' });
		check(true, 'moved folder leaves the listing');
		await page.goto(`${BASE}/library/fMovies00000001`, { waitUntil: 'networkidle' });
		check(await page.getByRole('link', { name: 'Renamed folder' }).isVisible(), 'and is in Movies');
		await menuPick(page, 'Options for Renamed folder', 'Delete');
		await page.getByRole('dialog', { name: /Delete “Renamed folder”/ }).waitFor();
		await page.getByRole('button', { name: 'Delete', exact: true }).click();
		await page.getByRole('link', { name: 'Renamed folder' }).waitFor({ state: 'detached' });
		check(true, 'folder deleted after confirm');

		// Bulk: select two files at the root, move them to Anime, then delete one.
		await page.goto(`${BASE}/library`, { waitUntil: 'networkidle' });
		await page.getByRole('checkbox', { name: 'Select Big Buck Bunny (2008).mp4' }).click();
		await page.getByRole('checkbox', { name: 'Select Tears of Steel.mkv' }).click();
		check(await page.getByText('2 selected').isVisible(), 'bulk bar shows "2 selected"');
		await shot(page, 'bulk-bar');
		await page.getByRole('toolbar').getByRole('button', { name: /Move/ }).click();
		await page.getByRole('dialog').getByRole('treeitem', { name: 'Anime' }).click();
		await page.getByRole('button', { name: 'Move here' }).click();
		await page.getByText(/Moved 2 items to Anime/).waitFor();
		check(true, 'bulk move');
		await page.goto(`${BASE}/library/fAnime00000001`, { waitUntil: 'networkidle' });
		await page.getByRole('checkbox', { name: 'Select all' }).click();
		await page.getByRole('toolbar').getByRole('button', { name: 'Delete' }).click();
		await page.getByRole('dialog', { name: /Delete 2 items/ }).waitFor();
		await page.getByRole('dialog').getByRole('button', { name: 'Delete', exact: true }).click();
		await page.getByText('This folder is empty. Drop files here or use Upload.').waitFor();
		check(true, 'bulk delete → empty folder state');

		// Search
		await page.goto(`${BASE}/library`, { waitUntil: 'networkidle' });
		const search = page.getByRole('searchbox', { name: 'Search the library' });
		await search.fill('e');
		check(
			await page.getByText('Type at least 2 characters to search.').isVisible(),
			'search needs 2 chars'
		);
		await search.fill('spring');
		await page.getByText(/1 result for “spring”/).waitFor();
		check(
			await page.getByText('Library / Movies / 2024').isVisible(),
			'search shows each file’s folder'
		);
		await search.fill('zzzz');
		await page.getByText('No files match “zzzz”.').waitFor();
		check(true, 'search empty state');
		check(real(errors).length === 0, `no console errors (${real(errors).join(' | ')})`);
		await context.close();
	}

	console.log('\n▶ preview (range playback), convert, live SSE flip, watch in room');
	await ctl('reset');
	{
		const { page, context, errors } = await newPage(browser, vp, 'dark', { view: 'list' });
		await page.goto(`${BASE}/library`, { waitUntil: 'networkidle' });
		await page.getByRole('button', { name: 'Big Buck Bunny (2008).mp4', exact: true }).click();
		const video = page.getByRole('dialog').locator('video');
		await video.waitFor();
		await page.waitForFunction(
			() => (document.querySelector<HTMLVideoElement>('[role=dialog] video')?.readyState ?? 0) >= 1,
			null,
			{ timeout: 10_000 }
		);
		const dur = await video.evaluate((v: HTMLVideoElement) => v.duration);
		check(dur > 7 && dur < 9, `preview loads metadata via Range (duration ${dur.toFixed(1)} s)`);
		await shot(page, 'preview');
		await page.keyboard.press('Escape');

		await menuPick(page, 'Options for Tears of Steel.mkv', 'Convert');
		await page
			.locator('tr', { hasText: 'Tears of Steel' })
			.getByText('Processing…')
			.first()
			.waitFor();
		check(true, 'convert → Processing…');
		await page
			.locator('tr', { hasText: 'Tears of Steel' })
			.getByText('Processing…')
			.first()
			.waitFor({ state: 'detached', timeout: 8000 });
		check(
			!(await page
				.locator('tr', { hasText: 'Tears of Steel' })
				.getByText('Needs conversion')
				.count()),
			'after conversion the warning is gone'
		);

		await ctl('file', {
			id: 'processing00001',
			patch: { status: 'ready', duration: 720, thumbnail: '/api/files/processing00001/thumb?v=2' }
		});
		await page
			.locator('tr', { hasText: 'Cosmos Laundromat' })
			.getByText('Processing…')
			.first()
			.waitFor({ state: 'detached' });
		check(true, 'SSE file event flips processing → ready');

		await menuPick(page, 'Options for Big Buck Bunny (2008).mp4', 'Watch in room…');
		await page
			.getByRole('dialog', { name: 'Watch in room' })
			.getByRole('button', { name: /Movie night/ })
			.waitFor();
		await shot(page, 'watch-in-room');
		await page
			.getByRole('dialog')
			.getByRole('button', { name: /Movie night/ })
			.click();
		await page.waitForURL(/\/room\/mv8Kq2xA1z/, { timeout: 10_000 });
		const sent = wsLog.find((l) => l.startsWith('mv8Kq2xA1z'));
		check(
			sent?.includes('"fileId":"bigbuckbunny001"') && sent.includes('"mode":"now"'),
			'idle room → queue.add mode "now", then navigates'
		);
		await page.goto(`${BASE}/library`, { waitUntil: 'networkidle' });
		await menuPick(page, 'Options for Big Buck Bunny (2008).mp4', 'Watch in room…');
		await page
			.getByRole('dialog')
			.getByRole('button', { name: /F1 replays/ })
			.click();
		await page.waitForURL(/\/room\/f1watchpty/, { timeout: 10_000 });
		check(
			wsLog.some((l) => l.startsWith('f1watchpty') && l.includes('"mode":"last"')),
			'busy room → mode "last"'
		);
		check(
			errors.filter((e) => !/room/i.test(e)).length === 0,
			`no console errors (${errors.join(' | ')})`
		);
		await context.close();
	}

	console.log(
		'\n▶ downloads: probe ok / not a video / error, hold → start, schedule, progress, cancel, retry, open'
	);
	await ctl('reset');
	{
		const { page, context, errors } = await newPage(browser, vp, 'dark');
		await page.goto(`${BASE}/downloads`, { waitUntil: 'networkidle' });
		const field = page.getByRole('textbox', { name: 'Video link' });
		await field.fill('https://example.com/notvideo');
		await page.getByText('This link doesn’t contain a video.').waitFor();
		check(true, 'not-a-video probe shows the inline error');
		check(
			await page.getByRole('button', { name: 'Download' }).isDisabled(),
			'Download disabled for not-a-video'
		);
		await field.fill('https://example.com/error');
		await page.getByText(/Unsupported URL/).waitFor();
		check(true, 'probe error shows the server message');
		await field.fill('https://youtube.com/watch?v=ok1');
		await page.getByText('Caminandes 3: Llamigos — Blender Animation Studio').waitFor();
		check(true, 'probe preview row');
		await page.getByRole('radio', { name: 'Hold' }).click();
		await page.getByRole('button', { name: 'Download' }).click();
		await page.getByText('Download added on hold').waitFor();
		const heldRow = page.getByRole('listitem', { name: 'https://youtube.com/watch?v=ok1' });
		await heldRow.getByText('On hold').waitFor();
		check(true, 'hold → job "On hold"');
		await heldRow.getByRole('button', { name: 'Start now' }).click();
		await page
			.getByRole('listitem', { name: /Caminandes/ })
			.first()
			.getByText(/\d+% · .*MB\/s/)
			.waitFor({ timeout: 10_000 });
		check(true, 'start → progress line "NN% · x MB/s · …"');
		await page
			.getByRole('listitem', { name: /Caminandes/ })
			.first()
			.getByText('Completed', { exact: true })
			.waitFor({ timeout: 20_000 });
		check(true, 'completes live over SSE');
		await page
			.getByRole('listitem', { name: /Caminandes/ })
			.first()
			.getByRole('button', { name: 'Open in library' })
			.click();
		await page.waitForURL(/\/library\?file=/);
		check(true, 'open in library → /library?file=…');
		await page.goto(`${BASE}/downloads`, { waitUntil: 'networkidle' });

		await field.fill('https://example.com/later-video');
		await page.getByRole('radio', { name: 'Later…' }).click();
		const t = new Date(Date.now() + 26 * 3600_000);
		const p2 = (n: number) => String(n).padStart(2, '0');
		await page
			.getByLabel('Start at')
			.fill(`${t.getFullYear()}-${p2(t.getMonth() + 1)}-${p2(t.getDate())}T08:15`);
		await page.getByRole('button', { name: 'Download' }).click();
		await page.getByText(/Download scheduled for/).waitFor();
		check(
			await page
				.getByText(/Starts tomorrow 08:15|Starts .* 08:15/)
				.first()
				.isVisible(),
			'scheduled job shows "Starts … 08:15"'
		);

		await field.fill('https://example.com/fail-video');
		await page.getByRole('radio', { name: 'Now' }).click();
		await page.getByRole('button', { name: 'Download' }).click();
		const failRow = page.getByRole('listitem', { name: /Caminandes/ }).first();
		await failRow.getByText('Failed', { exact: true }).waitFor({ timeout: 15_000 });
		check(await failRow.getByText(/HTTP Error 404/).isVisible(), 'failed job shows the error text');
		await failRow.getByRole('button', { name: 'Retry' }).click();
		await failRow.getByText(/Downloading|Checking link|Queued/).waitFor();
		check(true, 'retry re-queues');
		await failRow.getByRole('button', { name: 'Cancel' }).click();
		await failRow.getByText('Cancelled', { exact: true }).waitFor();
		check(true, 'cancel → Cancelled');
		await failRow.getByRole('button', { name: 'Remove' }).click();
		await sleep(500);
		const st = await state();
		check(
			st.log.some((l) => /^DELETE \/downloads\//.test(l)),
			'remove deletes the job'
		);
		check(real(errors).length === 0, `no console errors (${real(errors).join(' | ')})`);

		// Prefill from ?url=
		await page.goto(`${BASE}/downloads?url=${encodeURIComponent('https://youtu.be/prefilled')}`, {
			waitUntil: 'networkidle'
		});
		await page.getByText('Caminandes 3: Llamigos — Blender Animation Studio').waitFor();
		check((await field.inputValue()) === 'https://youtu.be/prefilled', '?url= prefills and probes');
		await context.close();
	}

	console.log('\n▶ permissions: a viewer sees no manage actions');
	await ctl('reset');
	await ctl('user', { as: 'viewer' });
	{
		const { page, context } = await newPage(browser, vp, 'dark', { view: 'list' });
		await page.goto(`${BASE}/library`, { waitUntil: 'networkidle' });
		await page.getByRole('button', { name: 'Options for Big Buck Bunny (2008).mp4' }).click();
		await sleep(250);
		const items = await page.getByRole('menuitem').allTextContents();
		check(
			!items.some((t) => /Rename|Move|Delete|Convert/.test(t)) &&
				items.some((t) => /Watch in room/.test(t)),
			`viewer menu: ${items.map((s) => s.trim()).join(', ')}`
		);
		check(
			!(await page.getByRole('checkbox', { name: /^Select / }).count()),
			'viewer has no checkboxes'
		);
		check(
			(await page.getByRole('button', { name: 'Upload' }).getAttribute('aria-disabled')) === 'true',
			'Upload disabled with a reason'
		);
		await context.close();
	}
	await ctl('user', { as: 'admin' });
}

/* ------------------------------------------------------------------ screenshots ------ */

type Shot = {
	name: string;
	path: string;
	view?: 'grid' | 'list';
	setup?: () => Promise<void>;
	act?: (page: Page, vp: Viewport) => Promise<void>;
	full?: boolean;
	/** Intercept /api/library (skeleton / error states). */
	library?: 'hang' | 'error';
	only?: string[];
};

const SHOTS: Shot[] = [
	{ name: 'lib-root-list', path: '/library', view: 'list', full: true },
	{ name: 'lib-root-grid', path: '/library', view: 'grid', full: true },
	{ name: 'lib-folder-grid', path: '/library/fMovies00000001', view: 'grid' },
	{ name: 'lib-folder-list', path: '/library/fMovies2024xxx1', view: 'list' },
	{ name: 'lib-empty', path: '/library/fEmpty00000001', view: 'list' },
	{ name: 'lib-skeleton-list', path: '/library', view: 'list', library: 'hang' },
	{ name: 'lib-skeleton-grid', path: '/library', view: 'grid', library: 'hang' },
	{ name: 'lib-error', path: '/library', view: 'list', library: 'error' },
	{ name: 'lib-missing-folder', path: '/library/nope', view: 'list' },
	{
		name: 'lib-search',
		path: '/library',
		view: 'list',
		act: async (page) => {
			await page.getByRole('searchbox').fill('mp4');
			await page.getByText(/results? for/).waitFor();
			await sleep(300);
		}
	},
	{
		name: 'lib-menu',
		path: '/library',
		view: 'list',
		act: async (page) => {
			await page.getByRole('button', { name: 'Options for Tears of Steel.mkv' }).click();
			await sleep(350);
		}
	},
	{
		name: 'lib-menu-grid',
		path: '/library',
		view: 'grid',
		act: async (page) => {
			await page.getByRole('button', { name: 'Options for Big Buck Bunny (2008).mp4' }).click();
			await sleep(350);
		}
	},
	{
		name: 'lib-bulk',
		path: '/library',
		view: 'list',
		act: async (page) => {
			await page.getByRole('checkbox', { name: 'Select Big Buck Bunny (2008).mp4' }).click();
			await page.getByRole('checkbox', { name: 'Select Movies' }).click();
			await sleep(200);
		}
	},
	{
		name: 'lib-bulk-grid',
		path: '/library',
		view: 'grid',
		act: async (page, vp) => {
			const card = page.getByRole('listitem').filter({ hasText: 'Big Buck Bunny' }).first();
			if (vp.name === 'phone') {
				// long-press on touch
				const box = (await card.boundingBox())!;
				const cdp = await page.context().newCDPSession(page);
				const pt = { x: box.x + box.width / 2, y: box.y + 40 };
				await cdp.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [pt] });
				await sleep(700);
				await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
			} else {
				await page.getByRole('checkbox', { name: 'Select Big Buck Bunny (2008).mp4' }).click();
			}
			await sleep(300);
		}
	},
	{
		name: 'lib-move',
		path: '/library',
		view: 'list',
		act: async (page) => {
			await menuPick(page, 'Options for Movies', 'Move…');
			await page.getByRole('dialog').getByRole('treeitem', { name: 'Anime' }).waitFor();
			await page.getByRole('button', { name: 'Expand Movies' }).click();
			await sleep(300);
		}
	},
	{
		name: 'lib-preview',
		path: '/library',
		view: 'list',
		act: async (page) => {
			await page
				.getByRole('button', { name: 'Big Buck Bunny (2008).mp4', exact: true })
				.first()
				.click();
			await page.getByRole('dialog').locator('video').waitFor();
			await sleep(1200);
		}
	},
	{
		name: 'lib-preview-audio',
		path: '/library',
		view: 'list',
		act: async (page) => {
			await page
				.getByRole('button', { name: 'Rainy café — 2 hour mix.mp3', exact: true })
				.first()
				.click();
			await sleep(800);
		}
	},
	{
		name: 'lib-preview-transcode',
		path: '/library',
		view: 'list',
		act: async (page) => {
			await page.getByRole('button', { name: 'Tears of Steel.mkv', exact: true }).first().click();
			await sleep(800);
		}
	},
	{
		name: 'lib-new-folder',
		path: '/library',
		view: 'list',
		act: async (page) => {
			await page.getByRole('button', { name: 'New folder' }).first().click();
			await page.getByRole('dialog').getByLabel('Name').fill('Movies');
			await page.getByRole('button', { name: 'Create folder' }).click();
			await page.getByText(/already exists/).waitFor();
			await sleep(200);
		}
	},
	{
		name: 'lib-drag',
		path: '/library/fMovies00000001',
		view: 'grid',
		act: async (page) => {
			await page.evaluate(() => {
				const dt = new DataTransfer();
				dt.items.add(new File(['x'], 'a.mp4', { type: 'video/mp4' }));
				window.dispatchEvent(new DragEvent('dragenter', { dataTransfer: dt, bubbles: true }));
			});
			await sleep(300);
		}
	},
	{
		name: 'lib-watch',
		path: '/library',
		view: 'list',
		act: async (page) => {
			await menuPick(page, 'Options for Big Buck Bunny (2008).mp4', 'Watch in room…');
			await page
				.getByRole('dialog')
				.getByRole('button', { name: /Movie night/ })
				.waitFor();
			await sleep(300);
		}
	},
	{
		name: 'lib-add-url',
		path: '/library/fMovies00000001',
		view: 'list',
		act: async (page) => {
			await page.getByRole('button', { name: 'Add from URL' }).first().click();
			await page
				.getByRole('textbox', { name: 'Video link' })
				.fill('https://youtube.com/watch?v=abc');
			await page.getByText('Caminandes 3').waitFor();
			await sleep(300);
		}
	},
	{
		name: 'tray-expanded',
		path: '/library',
		view: 'list',
		act: async (page) => trayScene(page, true)
	},
	{
		name: 'tray-collapsed',
		path: '/library',
		view: 'grid',
		act: async (page) => trayScene(page, false)
	},
	{
		name: 'tray-on-downloads',
		path: '/downloads',
		act: async (page) => trayScene(page, true)
	},
	{
		name: 'dl-list',
		path: '/downloads',
		full: true,
		setup: () => ctl('freeze', { downloads: true })
	},
	{ name: 'dl-empty', path: '/downloads', setup: () => ctl('reset', { empty: true }) },
	{
		name: 'dl-add-ok',
		path: '/downloads',
		setup: () => ctl('freeze', { downloads: true }),
		act: async (page) => {
			await page
				.getByRole('textbox', { name: 'Video link' })
				.fill('https://youtube.com/watch?v=abc');
			await page.getByText('Caminandes 3').waitFor();
			await sleep(200);
		}
	},
	{
		name: 'dl-add-loading',
		path: '/downloads',
		setup: () => ctl('freeze', { downloads: true }),
		act: async (page) => {
			await page.getByRole('textbox', { name: 'Video link' }).fill('https://example.com/slow');
			await page.getByText(/Still checking/).waitFor({ timeout: 8000 });
		}
	},
	{
		name: 'dl-add-notvideo',
		path: '/downloads',
		setup: () => ctl('freeze', { downloads: true }),
		act: async (page) => {
			await page.getByRole('textbox', { name: 'Video link' }).fill('https://example.com/notvideo');
			await page.getByText('This link doesn’t contain a video.').waitFor();
			await sleep(200);
		}
	},
	{
		name: 'dl-add-error',
		path: '/downloads',
		setup: () => ctl('freeze', { downloads: true }),
		act: async (page) => {
			await page.getByRole('textbox', { name: 'Video link' }).fill('https://example.com/error');
			await page.getByText(/Unsupported URL/).waitFor();
			await sleep(200);
		}
	},
	{
		name: 'dl-add-later',
		path: '/downloads',
		setup: () => ctl('freeze', { downloads: true }),
		act: async (page) => {
			await page
				.getByRole('textbox', { name: 'Video link' })
				.fill('https://youtube.com/watch?v=abc');
			await page.getByRole('radio', { name: 'Later…' }).click();
			await page.getByText('Caminandes 3').waitFor();
			await sleep(200);
		}
	},
	{
		name: 'dl-folder-picker',
		path: '/downloads',
		setup: () => ctl('freeze', { downloads: true }),
		act: async (page) => {
			await page.getByRole('button', { name: /Save to/ }).click();
			await page.getByRole('dialog').getByRole('treeitem', { name: 'Anime' }).waitFor();
			await sleep(300);
		}
	}
];

/** Puts several uploads in different states into the tray. */
async function trayScene(page: Page, expanded: boolean) {
	const input = page.locator('input[type=file][multiple]');
	const MB = 1024 * 1024;
	const add = async (files: { name: string; size: number }[]) => {
		if (await input.count()) {
			await input.setInputFiles(
				files.map((f) => ({ name: f.name, mimeType: 'video/mp4', buffer: bytes(f.size) }))
			);
		}
	};
	if (!(await input.count())) {
		// Not on the library page: start them there, then come back.
		const here = page.url();
		await page.goto(`${BASE}/library`, { waitUntil: 'networkidle' });
		await trayScene(page, expanded);
		await page.goto(here, { waitUntil: 'networkidle' });
		await sleep(600);
		return;
	}
	await add([{ name: 'Short clip.mp4', size: 256 * 1024 }]);
	await page.getByText('1 upload complete').waitFor({ timeout: 10_000 });
	await ctl('throttle', { bps: 900 * 1024 });
	await ctl('faults', {
		chunk: [{ kind: 'status', status: 413, message: 'Files may be at most 20 GB.' }]
	});
	await add([
		{ name: 'Rejected because it is far too big for this server.mp4', size: 3 * MB },
		{ name: 'Family dinner 2024-12-24 (full evening, uncut).mp4', size: 40 * MB },
		{ name: 'Concert.mkv', size: 40 * MB },
		{ name: 'Waiting in the queue.mov', size: 20 * MB }
	]);
	await page
		.getByText(/MB\/s|KB\/s/)
		.first()
		.waitFor({ timeout: 10_000 });
	await page.getByRole('button', { name: 'Pause Concert.mkv' }).click();
	await sleep(2500);
	if (!expanded)
		await page
			.getByRole('button', { name: /uploads$/i })
			.first()
			.click();
	await sleep(400);
}

async function shots(browser: Browser) {
	const list = SHOTS.filter((s) => !filters.length || filters.some((f) => s.name.includes(f)));
	for (const s of list) {
		for (const vp of VIEWPORTS) {
			for (const theme of THEMES) {
				// Dark at every size; light at desktop only (keeps the set small).
				if (theme === 'light' && vp.name !== 'desktop') continue;
				await ctl('reset');
				await ctl('user', { as: 'admin' });
				await s.setup?.();
				const { page, context, errors } = await newPage(browser, vp, theme, { view: s.view });
				if (s.library) {
					await page.route(
						(u) => u.pathname === '/api/library',
						(route) =>
							s.library === 'hang'
								? undefined
								: route.fulfill({
										status: 500,
										contentType: 'application/json',
										body: JSON.stringify({
											error: {
												code: 'internal',
												message: 'The database is locked. Try again in a moment.'
											}
										})
									})
					);
				}
				await page.goto(`${BASE}${s.path}`, {
					waitUntil: s.library === 'hang' ? 'domcontentloaded' : 'networkidle'
				});
				await sleep(s.library === 'hang' ? 800 : 300);
				try {
					await s.act?.(page, vp);
				} catch (e) {
					console.warn(`  ! ${s.name} ${vp.name} ${theme}: ${(e as Error).message.split('\n')[0]}`);
				}
				await page.screenshot({
					path: path.join(OUT, `${s.name}--${vp.name}--${theme}.png`),
					fullPage: s.full ?? false,
					animations: 'disabled'
				});
				const relevant = errors.filter((e) => !/Failed to load resource|events|WebSocket/.test(e));
				if (relevant.length)
					console.warn(`  ! ${s.name} ${vp.name} ${theme}:`, relevant.join(' | '));
				await context.close();
				await ctl('throttle', { bps: 0 });
				await ctl('faults', { chunk: [] });
			}
		}
		console.log(`✓ ${s.name}`);
	}
}

async function main() {
	await mkdir(OUT, { recursive: true });
	start('node', ['scripts/mock-server.ts'], {
		MOCK_PORT: '18082',
		MOCK_MEDIA: MEDIA,
		MOCK_CHUNK: String(1024 * 1024)
	});
	start(
		'npx',
		['vite', 'dev', '--host', '127.0.0.1', '--port', '5175', '--strictPort', '--bypass-lock'],
		{
			SAMEFRAME_API: MOCK
		}
	);
	let browser: Browser | null = null;
	try {
		await waitFor(`${MOCK}/__mock/state`);
		await waitFor(BASE);
		browser = await chromium.launch({
			channel: 'chrome',
			args: ['--disable-gpu', '--disable-dev-shm-usage']
		});
		// Warm-up so Vite's dependency optimisation doesn't reload pages mid-test.
		{
			const { page, context } = await newPage(browser, VIEWPORTS[2], 'dark');
			for (const p of ['/library', '/library/fMovies00000001', '/downloads', '/room/mv8Kq2xA1z']) {
				await page.goto(BASE + p, { waitUntil: 'networkidle' }).catch(() => {});
			}
			await sleep(1500);
			await context.close();
		}
		if (mode === 'all' || mode === 'flows') {
			try {
				await flows(browser);
			} catch (e) {
				failures++;
				console.log(`  ✗ flow aborted: ${(e as Error).message.split('\n')[0]}`);
				let i = 0;
				for (const c of browser.contexts()) {
					for (const p of c.pages()) {
						await p.screenshot({ path: path.join(OUT, `flow-FAILED-${i++}.png`) });
					}
				}
			}
		}
		if (mode === 'all' || mode === 'shots') await shots(browser);
	} finally {
		await browser?.close();
		stopAll();
	}
	console.log(failures ? `\n${failures} check(s) FAILED` : '\nall checks passed');
	process.exitCode = failures ? 1 : 0;
}

await main();
