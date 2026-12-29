/** Setup helpers for the room e2e tests: REST calls with the required Origin header. */
import { readFile, stat } from 'node:fs/promises';
import path from 'node:path';
import {
	test,
	type APIRequestContext,
	type Browser,
	type BrowserContext,
	type BrowserContextOptions,
	type Page
} from '@playwright/test';

export const env = {
	base: process.env.E2E_BASE_URL ?? 'http://localhost:5174',
	media: process.env.E2E_MEDIA_URL ?? 'http://127.0.0.1:18181',
	mediaDir: process.env.E2E_MEDIA_DIR ?? '',
	adminUser: process.env.E2E_ADMIN_USER ?? 'admin',
	adminPass: process.env.E2E_ADMIN_PASSWORD ?? 'changeme123',
	userName: process.env.E2E_USER ?? 'bea',
	userPass: process.env.E2E_USER_PASSWORD ?? 'bea-password1'
};

const origin = () => new URL(env.base).origin;

/** The mode of the server under test (`SAMEFRAME_MODE`); null = unreachable or it does not say. */
const siteMode = await readMode();

async function readMode(): Promise<string | null> {
	try {
		const res = await fetch(new URL('/api/site', env.base));
		return ((await res.json()) as { mode?: string }).mode ?? null;
	} catch {
		return null;
	}
}

/**
 * Skips the whole spec file on a server in the other mode: the specs of the self-hosted behaviour
 * need `private`, production.spec.ts needs `production`. An unreachable server skips nothing, so
 * that the specs fail instead of looking fine.
 */
export function onlyInMode(mode: 'private' | 'production') {
	test.skip(
		siteMode !== null && siteMode !== mode,
		`needs a server with SAMEFRAME_MODE=${mode}; this one runs in ${siteMode} mode`
	);
}

/**
 * A browser context whose room pages expose their store as `window.__sameframeRoom` (which the
 * probes below read) — also in production builds, so the suite can run against the backend.
 */
export async function newE2EContext(
	browser: Browser,
	viewport: { width: number; height: number },
	options: BrowserContextOptions = {}
): Promise<BrowserContext> {
	const ctx = await browser.newContext({ viewport, baseURL: env.base, ...options });
	await ctx.addInitScript(() => {
		(window as unknown as { __sameframeE2E?: boolean }).__sameframeE2E = true;
	});
	return ctx;
}

async function call<T>(
	req: APIRequestContext,
	method: 'GET' | 'POST' | 'PATCH' | 'DELETE',
	url: string,
	data?: unknown,
	ok: number[] = []
): Promise<T> {
	const res = await req.fetch(url, {
		method,
		data: data === undefined ? undefined : data,
		headers: {
			Origin: origin(),
			...(data !== undefined ? { 'Content-Type': 'application/json' } : {})
		}
	});
	if (!res.ok() && !ok.includes(res.status())) {
		throw new Error(`${method} ${url} → ${res.status()} ${await res.text()}`);
	}
	const text = await res.text();
	return (text ? JSON.parse(text) : undefined) as T;
}

export const api = {
	get: <T>(r: APIRequestContext, url: string) => call<T>(r, 'GET', url),
	post: <T>(r: APIRequestContext, url: string, data?: unknown, ok?: number[]) =>
		call<T>(r, 'POST', url, data ?? {}, ok),
	patch: <T>(r: APIRequestContext, url: string, data: unknown) => call<T>(r, 'PATCH', url, data)
};

export async function login(req: APIRequestContext, username: string, password: string) {
	await api.post(req, '/api/auth/login', { username, password });
}

/** Creates the regular user unless it exists. */
export async function ensureUser(admin: APIRequestContext) {
	await api.post(
		admin,
		'/api/admin/users',
		{ username: env.userName, password: env.userPass, displayName: 'Bea' },
		[409]
	);
}

export async function createRoom(admin: APIRequestContext, name: string): Promise<string> {
	const r = await api.post<{ room: { id: string } }>(admin, '/api/rooms', { name });
	return r.room.id;
}

type LibraryFile = { id: string; name: string; status: string };

/** Uploads a local file through the resumable upload API and waits until it is ready. */
export async function uploadLibraryFile(
	req: APIRequestContext,
	file: string
): Promise<LibraryFile> {
	const size = (await stat(file)).size;
	const name = `e2e-${Date.now()}-${path.basename(file)}`;
	const { upload } = await api.post<{ upload: { id: string; chunkSize: number } }>(
		req,
		'/api/uploads',
		{
			name,
			size,
			folderId: null
		}
	);
	const bytes = await readFile(file);
	for (let off = 0; off < size; off += upload.chunkSize) {
		const chunk = bytes.subarray(off, Math.min(size, off + upload.chunkSize));
		const res = await req.fetch(`/api/uploads/${upload.id}?offset=${off}`, {
			method: 'PATCH',
			data: chunk,
			headers: { Origin: origin(), 'Content-Type': 'application/octet-stream' }
		});
		if (!res.ok()) throw new Error(`chunk at ${off}: ${res.status()} ${await res.text()}`);
	}
	let { file: f } = await api.post<{ file: LibraryFile }>(
		req,
		`/api/uploads/${upload.id}/complete`
	);
	for (let i = 0; i < 120 && f.status === 'processing'; i++) {
		await new Promise((r) => setTimeout(r, 500));
		f = (await api.get<{ file: LibraryFile }>(req, `/api/files/${f.id}`)).file;
	}
	if (f.status !== 'ready') throw new Error(`library file ended as ${f.status}`);
	return f;
}

/* ---- in-page probes (window.__sameframeRoom, see newE2EContext) ---------------------------- */

export type Probe = {
	t: number;
	paused: boolean;
	target: number | null;
	playing: boolean;
	mediaId: string | null;
	rate: number;
	src: string;
};

/** Snapshot of the <video> element and the room's own target position. */
export function probe(page: Page): Promise<Probe> {
	return page.evaluate(() => {
		const v = document.querySelector<HTMLVideoElement>('[data-testid="video"]');
		type R = {
			position(): number;
			playback: { playing: boolean; media: { id: string } | null };
		};
		const room = (window as unknown as { __sameframeRoom?: R }).__sameframeRoom;
		return {
			t: v?.currentTime ?? -1,
			paused: v?.paused ?? true,
			target: room ? room.position() : null,
			playing: room?.playback.playing ?? false,
			mediaId: room?.playback.media?.id ?? null,
			rate: v?.playbackRate ?? 1,
			src: v?.currentSrc ?? ''
		};
	});
}

/** Both players sampled in the same instant. */
export async function probeBoth(a: Page, b: Page) {
	const [pa, pb] = await Promise.all([probe(a), probe(b)]);
	return { a: pa, b: pb, diff: Math.abs(pa.t - pb.t) };
}

/** Removes focus from text fields so player shortcuts reach the page. */
export async function blur(page: Page) {
	await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur?.());
}
