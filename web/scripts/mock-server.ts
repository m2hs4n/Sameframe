/**
 * A stateful stand-in for the Sameframe server's library, uploads, downloads and events APIs
 * (docs/PROTOCOL.md §2.6–2.9), for driving the real UI without the Rust backend.
 *
 *   MOCK_PORT=18082 MOCK_MEDIA=/path/to/media node scripts/mock-server.ts
 *   SAMEFRAME_API=http://127.0.0.1:18082 npx vite dev --port 5175
 *
 * Control endpoints (not part of the protocol) under /__mock/:
 *   POST /__mock/reset                     fresh fixtures (+ { empty: true } for an empty library)
 *   POST /__mock/user   { as: "admin" | "uploader" | "viewer" }
 *   POST /__mock/faults { chunk: [ { kind: "drop", keep: 1000 } | { kind: "conflict" } | { kind: "status", status: 503 } ] }
 *   POST /__mock/throttle { bps }          upload read rate (bytes/s, 0 = unlimited)
 *   POST /__mock/freeze { downloads: bool } stop/start the fake download worker
 *   POST /__mock/emit   { event, data }    push an SSE event
 *   GET  /__mock/state                     uploads, faults, last WS command …
 */
import { createReadStream, statSync } from 'node:fs';
import { createServer, type IncomingMessage, type ServerResponse } from 'node:http';
import path from 'node:path';
import type {
	DownloadJob,
	DownloadProbe,
	Folder,
	LibraryFile,
	User
} from '../src/lib/api/types.ts';
import * as fx from './fixtures.ts';
import * as lfx from './library-fixtures.ts';

const PORT = Number(process.env.MOCK_PORT ?? 18082);
const MEDIA = process.env.MOCK_MEDIA ?? '/tmp';
const CHUNK = Number(process.env.MOCK_CHUNK ?? 2 * 1024 * 1024);
const MAX_SIZE = 20 * 1024 ** 3;

type ChunkFault =
	| { kind: 'drop'; keep: number }
	| { kind: 'conflict' }
	| { kind: 'status'; status: number; message?: string };

type Upload = {
	id: string;
	name: string;
	size: number;
	folderId: string | null;
	received: number;
};

const uploader: User = {
	...fx.viewer,
	id: 'u_sam',
	username: 'sam',
	displayName: 'Sam Rivera',
	avatarColor: '#46a758',
	canCreateRooms: true,
	canUpload: true,
	canDownload: true
};

const USERS: Record<string, User> = { admin: fx.admin, uploader, viewer: fx.viewer };

let me: User = fx.admin;
let folders: Folder[] = [];
let files: LibraryFile[] = [];
let jobs: DownloadJob[] = [];
let uploads = new Map<string, Upload>();
let faults: ChunkFault[] = [];
let throttle = 0;
let frozen = false;
let seq = 1;
const log: string[] = [];
const sse = new Set<ServerResponse>();

function reset(empty = false) {
	folders = empty ? [] : lfx.folders();
	files = empty ? [] : lfx.files();
	jobs = empty ? [] : lfx.downloads();
	uploads = new Map();
	faults = [];
	throttle = 0;
	frozen = false;
	log.length = 0;
}
reset();

const newId = (p: string) => `${p}${(seq++).toString(36).padStart(14, '0')}`.slice(0, 16);
const ref = (u: User) => ({ id: u.id, name: u.displayName, avatarColor: u.avatarColor });
const isAdmin = () => me.role === 'admin';
const can = (flag: 'canUpload' | 'canDownload' | 'canManageLibrary') => isAdmin() || me[flag];

function emit(event: string, data: unknown) {
	const line = `event: ${event}\ndata: ${JSON.stringify(data)}\n\n`;
	for (const res of sse) res.write(line);
}

/* ------------------------------------------------------------------ helpers ---------- */

function send(
	res: ServerResponse,
	status: number,
	body?: unknown,
	headers: Record<string, string> = {}
) {
	if (body === undefined) {
		res.writeHead(status, headers).end();
		return;
	}
	res.writeHead(status, { 'Content-Type': 'application/json', ...headers });
	res.end(JSON.stringify(body));
}

function fail(res: ServerResponse, status: number, code: string, message: string, headers = {}) {
	send(res, status, { error: { code, message } }, headers);
}

async function readJson(req: IncomingMessage): Promise<Record<string, unknown>> {
	const chunks: Buffer[] = [];
	for await (const c of req) chunks.push(c as Buffer);
	const text = Buffer.concat(chunks).toString('utf8');
	return text ? (JSON.parse(text) as Record<string, unknown>) : {};
}

const PALETTE = [
	['#e5484d', '#3e1212'],
	['#46a758', '#0b3d2e'],
	['#3e63dd', '#101d46'],
	['#ffb224', '#4a2900'],
	['#8e4ec6', '#2b0e44'],
	['#12a594', '#04312c']
];

function thumbSvg(seed: string) {
	let h = 0;
	for (const c of seed) h = (h * 31 + c.charCodeAt(0)) >>> 0;
	const [a, b] = PALETTE[h % PALETTE.length];
	return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 180"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient></defs><rect width="320" height="180" fill="url(#g)"/><circle cx="${60 + (h % 200)}" cy="64" r="34" fill="#fff" fill-opacity=".22"/><path d="M0 150 Q80 100 160 140 T320 120 V180 H0Z" fill="#000" fill-opacity=".25"/></svg>`;
}

function serveFile(
	req: IncomingMessage,
	res: ServerResponse,
	file: string,
	extra: Record<string, string>
) {
	const { size } = statSync(file);
	const range = /bytes=(\d*)-(\d*)/.exec(req.headers.range ?? '');
	const type = file.endsWith('.mp3') ? 'audio/mpeg' : 'video/mp4';
	if (range) {
		const start = range[1] ? Number(range[1]) : 0;
		const end = range[2] ? Math.min(Number(range[2]), size - 1) : size - 1;
		res.writeHead(206, {
			'Content-Type': type,
			'Content-Range': `bytes ${start}-${end}/${size}`,
			'Content-Length': String(end - start + 1),
			'Accept-Ranges': 'bytes',
			...extra
		});
		createReadStream(file, { start, end }).pipe(res);
	} else {
		res.writeHead(200, {
			'Content-Type': type,
			'Content-Length': String(size),
			'Accept-Ranges': 'bytes',
			...extra
		});
		createReadStream(file).pipe(res);
	}
}

/** Pretend to run the processing pipeline (ARCHITECTURE §8.2) on an uploaded file. */
function processFile(file: LibraryFile, delay = 2500) {
	setTimeout(() => {
		const f = files.find((x) => x.id === file.id);
		if (!f) return;
		const media = /\.(mp4|mkv|mov|webm|m4v|mp3|m4a|flac|ogg|opus|wav|bin)$/i.test(f.name);
		if (!media) {
			Object.assign(f, {
				status: 'failed',
				error: 'This is not a playable audio or video file.',
				mime: 'application/octet-stream'
			});
		} else {
			const audio = /\.(mp3|m4a|flac|ogg|opus|wav)$/i.test(f.name);
			Object.assign(f, {
				status: 'ready',
				kind: audio ? 'audio' : 'video',
				mime: audio ? 'audio/mpeg' : 'video/mp4',
				duration: audio ? 6 : 8,
				width: audio ? null : 640,
				height: audio ? null : 360,
				videoCodec: audio ? null : /hevc/i.test(f.name) ? 'hevc' : 'h264',
				audioCodec: audio ? 'mp3' : 'aac',
				container: audio ? 'mp3' : 'mov,mp4,m4a,3gp,3g2,mj2',
				compat: /hevc/i.test(f.name) ? 'transcode' : 'ok',
				thumbnail: audio ? null : `/api/files/${f.id}/thumb?v=2`
			});
		}
		emit('file', f);
	}, delay);
}

/* ------------------------------------------------------------------ download worker -- */

function tickDownloads() {
	if (frozen) return;
	const now = Date.now();
	for (const j of jobs) {
		if (j.status === 'scheduled' && j.startAt && j.startAt <= now) {
			Object.assign(j, { status: 'queued', startAt: null });
			emit('download', j);
		}
	}
	const running = jobs.filter((j) => ['probing', 'downloading', 'processing'].includes(j.status));
	for (const j of running) {
		if (j.status === 'probing') {
			Object.assign(j, {
				status: 'downloading',
				title: j.title ?? 'Caminandes 3: Llamigos',
				thumbnail: j.thumbnail ?? '/thumbs/yt2.svg'
			});
		} else if (j.status === 'downloading') {
			j.progress = Math.min(1, j.progress + 0.12);
			j.speed = (2.5 + Math.random()) * 1024 ** 2;
			j.eta = Math.round(((1 - j.progress) / 0.12) * 0.6);
			if (/fail/.test(j.url) && j.progress > 0.3) {
				Object.assign(j, {
					status: 'failed',
					speed: null,
					eta: null,
					error: 'ERROR: [generic] Unable to download webpage: HTTP Error 404: Not Found',
					finishedAt: now
				});
			} else if (j.progress >= 1) {
				Object.assign(j, { status: 'processing', speed: null, eta: null });
			}
		} else if (j.status === 'processing') {
			const f = lfx.file({
				id: newId('dl'),
				name: `${j.title ?? 'video'}.mp4`,
				folderId: j.folderId,
				size: 210 * 1024 ** 2,
				duration: 150,
				owner: j.createdBy,
				source: 'download',
				sourceUrl: j.url,
				createdAt: now
			});
			files.push(f);
			emit('file', f);
			Object.assign(j, { status: 'completed', fileId: f.id, finishedAt: now });
		}
		emit('download', j);
	}
	if (running.length < 2) {
		const next = jobs
			.filter((j) => j.status === 'queued')
			.sort((a, b) => a.createdAt - b.createdAt)[0];
		if (next) {
			Object.assign(next, { status: 'probing', startedAt: now, progress: 0 });
			emit('download', next);
		}
	}
}
setInterval(tickDownloads, 600);

/* ------------------------------------------------------------------ routes ----------- */

async function handle(req: IncomingMessage, res: ServerResponse) {
	const url = new URL(req.url ?? '/', 'http://x');
	const p = url.pathname;
	const m = req.method ?? 'GET';

	/* ---- control ---- */
	if (p.startsWith('/__mock/')) {
		const body = m === 'POST' ? await readJson(req) : {};
		switch (p) {
			case '/__mock/reset':
				reset(!!body.empty);
				return send(res, 204);
			case '/__mock/user':
				me = USERS[String(body.as)] ?? fx.admin;
				return send(res, 204);
			case '/__mock/faults':
				faults = (body.chunk as ChunkFault[]) ?? [];
				return send(res, 204);
			case '/__mock/throttle':
				throttle = Number(body.bps ?? 0);
				return send(res, 204);
			case '/__mock/freeze':
				frozen = !!body.downloads;
				return send(res, 204);
			case '/__mock/emit':
				emit(String(body.event), body.data);
				return send(res, 204);
			case '/__mock/file': {
				// Patch a file and broadcast it (e.g. processing → ready).
				const f = files.find((x) => x.id === body.id);
				if (f) {
					Object.assign(f, body.patch);
					emit('file', f);
				}
				return send(res, 204);
			}
			case '/__mock/state':
				return send(res, 200, {
					uploads: [...uploads.values()],
					faults,
					log,
					files: files.map((f) => ({
						id: f.id,
						name: f.name,
						folderId: f.folderId,
						status: f.status
					})),
					folders,
					jobs: jobs.map((j) => ({ id: j.id, status: j.status }))
				});
		}
		return fail(res, 404, 'not_found', 'No such control.');
	}

	if (!p.startsWith('/api/')) return fail(res, 404, 'not_found', 'Not found.');
	const a = p.slice(4);
	log.push(`${m} ${a}${url.search}`);

	if (a === '/health') return send(res, 200, { status: 'ok', version: '0.1.0-mock' });
	if (a === '/auth/me' && m === 'GET') return send(res, 200, { user: me });
	if (a === '/events') {
		res.writeHead(200, {
			'Content-Type': 'text/event-stream',
			'Cache-Control': 'no-cache',
			Connection: 'keep-alive'
		});
		res.write(': hello\n\n');
		sse.add(res);
		const ping = setInterval(() => res.write(': ping\n\n'), 20_000);
		req.on('close', () => {
			clearInterval(ping);
			sse.delete(res);
		});
		return;
	}
	if (a === '/rooms' && m === 'GET') return send(res, 200, fx.roomsFor(me));
	if (a === '/rooms' && m === 'POST') {
		const body = await readJson(req);
		const room = {
			...fx.roomsFor(fx.admin).mine[0],
			id: 'newroom123',
			name: String(body.name),
			online: 0,
			nowPlaying: null,
			owner: ref(me),
			ownerId: me.id
		};
		return send(res, 201, { room });
	}
	if (a.startsWith('/rooms/') && m === 'GET') {
		return send(res, 200, { room: fx.roomsFor(fx.admin).mine[0], banned: false });
	}

	/* ---- thumbs (outside /api in fixtures) ---- */

	/* ---- library ---- */
	if (a === '/library' && m === 'GET') {
		const id = url.searchParams.get('folder');
		const folder = id ? folders.find((f) => f.id === id) : null;
		if (id && !folder) return fail(res, 404, 'not_found', 'No such folder.');
		const crumbs: Folder[] = [];
		for (let cur = folder ?? undefined; cur; cur = folders.find((f) => f.id === cur?.parentId)) {
			crumbs.unshift(cur);
		}
		const byName = (x: { name: string }, y: { name: string }) =>
			x.name.localeCompare(y.name, undefined, { sensitivity: 'base' });
		return send(res, 200, {
			folder: folder ?? null,
			breadcrumbs: crumbs,
			folders: folders.filter((f) => f.parentId === (id ?? null)).sort(byName),
			files: files.filter((f) => f.folderId === (id ?? null)).sort(byName)
		});
	}
	if (a === '/library/search') {
		const q = (url.searchParams.get('q') ?? '').toLowerCase();
		if (q.length < 2) return fail(res, 400, 'bad_request', 'Search needs at least 2 characters.');
		await new Promise((r) => setTimeout(r, 150));
		return send(res, 200, {
			files: files.filter((f) => f.name.toLowerCase().includes(q)).slice(0, 100)
		});
	}
	if (a === '/library/folders') return send(res, 200, { folders });
	if (a === '/folders' && m === 'POST') {
		if (!can('canUpload'))
			return fail(res, 403, 'forbidden', 'You are not allowed to create folders.');
		const body = await readJson(req);
		const name = (typeof body.name === 'string' ? body.name : '').trim();
		const parentId = (body.parentId as string | null) ?? null;
		if (
			folders.some((f) => f.parentId === parentId && f.name.toLowerCase() === name.toLowerCase())
		) {
			return fail(res, 409, 'conflict', `A folder named “${name}” already exists here.`);
		}
		const folder: Folder = {
			id: newId('fo'),
			parentId,
			name,
			createdBy: ref(me),
			createdAt: Date.now()
		};
		folders.push(folder);
		emit('folder', { parentId });
		return send(res, 201, { folder });
	}
	let mm = /^\/folders\/([^/]+)$/.exec(a);
	if (mm) {
		const f = folders.find((x) => x.id === mm![1]);
		if (!f) return fail(res, 404, 'not_found', 'No such folder.');
		if (m === 'PATCH') {
			const body = await readJson(req);
			const oldParent = f.parentId;
			if ('parentId' in body) {
				const target = body.parentId as string | null;
				for (
					let cur: string | null = target;
					cur;
					cur = folders.find((x) => x.id === cur)?.parentId ?? null
				) {
					if (cur === f.id)
						return fail(res, 400, 'bad_request', 'A folder can’t be moved into itself.');
				}
				f.parentId = target;
			}
			if (typeof body.name === 'string') f.name = body.name;
			emit('folder', { parentId: oldParent });
			if (oldParent !== f.parentId) emit('folder', { parentId: f.parentId });
			return send(res, 200, { folder: f });
		}
		if (m === 'DELETE') {
			const gone = new Set([f.id]);
			for (let grew = true; grew;) {
				grew = false;
				for (const x of folders) {
					if (x.parentId && gone.has(x.parentId) && !gone.has(x.id)) {
						gone.add(x.id);
						grew = true;
					}
				}
			}
			folders = folders.filter((x) => !gone.has(x.id));
			for (const x of files.filter((y) => y.folderId && gone.has(y.folderId)))
				emit('file.removed', { id: x.id, folderId: x.folderId });
			files = files.filter((y) => !(y.folderId && gone.has(y.folderId)));
			emit('folder', { parentId: f.parentId });
			return send(res, 204);
		}
	}
	mm = /^\/files\/([^/]+)(\/[a-z]+)?$/.exec(a);
	if (mm) {
		const f = files.find((x) => x.id === mm![1]);
		const sub = mm[2];
		if (!f) return fail(res, 404, 'not_found', 'No such file.');
		if (sub === '/thumb') {
			res.writeHead(200, { 'Content-Type': 'image/svg+xml', 'Cache-Control': 'max-age=3600' });
			return res.end(thumbSvg(f.id));
		}
		if (sub === '/stream' || sub === '/download') {
			if (f.status === 'processing') return fail(res, 409, 'conflict', 'Still processing.');
			const media = path.join(MEDIA, f.kind === 'audio' ? 'sample.mp3' : 'sample.mp4');
			return serveFile(
				req,
				res,
				media,
				sub === '/download'
					? { 'Content-Disposition': `attachment; filename="${encodeURIComponent(f.name)}"` }
					: {}
			);
		}
		if (sub === '/convert' && m === 'POST') {
			Object.assign(f, { status: 'processing' });
			emit('file', f);
			setTimeout(() => {
				Object.assign(f, { status: 'ready', compat: 'ok', videoCodec: 'h264', audioCodec: 'aac' });
				emit('file', f);
			}, 3000);
			return send(res, 202, { file: f });
		}
		if (!sub && m === 'GET') return send(res, 200, { file: f });
		if (!sub && m === 'PATCH') {
			const body = await readJson(req);
			const old = f.folderId;
			if (typeof body.name === 'string') f.name = body.name;
			if ('folderId' in body) f.folderId = body.folderId as string | null;
			emit('file', f);
			if (old !== f.folderId) emit('folder', { parentId: old });
			return send(res, 200, { file: f });
		}
		if (!sub && m === 'DELETE') {
			files = files.filter((x) => x !== f);
			emit('file.removed', { id: f.id, folderId: f.folderId });
			return send(res, 204);
		}
	}

	/* ---- uploads ---- */
	if (a === '/uploads' && m === 'POST') {
		if (!can('canUpload'))
			return fail(res, 403, 'forbidden', 'You are not allowed to upload files.');
		const body = await readJson(req);
		const size = Number(body.size);
		if (size > MAX_SIZE) return fail(res, 413, 'too_large', 'Files may be at most 20 GB.');
		const u: Upload = {
			id: newId('up'),
			name: String(body.name),
			size,
			folderId: (body.folderId as string) ?? null,
			received: 0
		};
		uploads.set(u.id, u);
		return send(res, 201, { upload: { id: u.id, received: 0, size, chunkSize: CHUNK } });
	}
	mm = /^\/uploads\/([^/]+)(\/complete)?$/.exec(a);
	if (mm) {
		const u = uploads.get(mm[1]);
		if (!u) return fail(res, 404, 'not_found', 'No such upload.');
		if (mm[2] && m === 'POST') {
			if (u.received !== u.size)
				return fail(res, 409, 'conflict', `Upload incomplete: ${u.received} of ${u.size} bytes.`);
			uploads.delete(u.id);
			const f = lfx.file({
				id: newId('fi'),
				name: u.name,
				folderId: u.folderId,
				size: u.size,
				status: 'processing',
				thumbnail: null,
				duration: null,
				width: null,
				height: null,
				owner: ref(me),
				createdAt: Date.now()
			});
			files.push(f);
			emit('file', f);
			processFile(f);
			return send(res, 200, { file: f });
		}
		if (m === 'GET')
			return send(res, 200, {
				upload: { id: u.id, received: u.received, size: u.size, chunkSize: CHUNK }
			});
		if (m === 'DELETE') {
			uploads.delete(u.id);
			return send(res, 204);
		}
		if (m === 'PATCH') return patchChunk(req, res, u, Number(url.searchParams.get('offset')));
	}

	/* ---- downloads ---- */
	if (a.startsWith('/downloads') && !can('canDownload')) {
		return fail(res, 403, 'forbidden', 'You are not allowed to download from links.');
	}
	if (a === '/downloads' && m === 'GET') {
		const mine = isAdmin() ? jobs : jobs.filter((j) => j.createdBy?.id === me.id);
		return send(res, 200, { downloads: [...mine].sort((x, y) => y.createdAt - x.createdAt) });
	}
	if (a === '/downloads/probe') {
		const body = await readJson(req);
		const u = String(body.url);
		await new Promise((r) => setTimeout(r, /slow/.test(u) ? 6000 : 700));
		if (/error/.test(u))
			return fail(res, 400, 'bad_request', 'Unsupported URL: this site isn’t supported by yt-dlp.');
		const probe: DownloadProbe = /notvideo/.test(u)
			? {
					title: 'Lo-fi radio — audio only',
					thumbnail: '/thumbs/yt2.svg',
					duration: 3600,
					isVideo: false,
					extractor: 'soundcloud'
				}
			: {
					title: 'Caminandes 3: Llamigos — Blender Animation Studio',
					thumbnail: '/thumbs/yt2.svg',
					duration: 150.4,
					isVideo: true,
					extractor: 'youtube'
				};
		return send(res, 200, probe);
	}
	if (a === '/downloads' && m === 'POST') {
		const body = await readJson(req);
		const now = Date.now();
		const startAt = (body.startAt as number | null) ?? null;
		const j: DownloadJob = {
			id: newId('dj'),
			url: String(body.url),
			title: null,
			thumbnail: null,
			folderId: (body.folderId as string | null) ?? null,
			quality: (body.quality as DownloadJob['quality']) ?? '1080',
			subtitles: body.subtitles !== false,
			status: body.hold ? 'held' : startAt && startAt > now ? 'scheduled' : 'queued',
			progress: 0,
			speed: null,
			eta: null,
			error: null,
			fileId: null,
			startAt: !body.hold && startAt && startAt > now ? startAt : null,
			createdBy: ref(me),
			createdAt: now,
			startedAt: null,
			finishedAt: null
		};
		jobs.push(j);
		emit('download', j);
		return send(res, 201, { download: j });
	}
	mm = /^\/downloads\/([^/]+)(?:\/(start|cancel|retry))?$/.exec(a);
	if (mm) {
		const id = mm[1];
		const j = jobs.find((x) => x.id === id);
		if (!j) return fail(res, 404, 'not_found', 'No such download.');
		const verb = mm[2];
		if (!verb && m === 'DELETE') {
			if (['queued', 'probing', 'downloading', 'processing'].includes(j.status)) {
				return fail(res, 409, 'conflict', 'Cancel this download before removing it.');
			}
			jobs = jobs.filter((x) => x !== j);
			emit('download.removed', { id: j.id });
			return send(res, 204);
		}
		if (verb === 'start') {
			if (!['held', 'scheduled'].includes(j.status))
				return fail(res, 409, 'conflict', 'Only held or scheduled downloads can be started.');
			Object.assign(j, { status: 'queued', startAt: null });
		} else if (verb === 'cancel') {
			if (!['held', 'scheduled', 'queued', 'probing', 'downloading'].includes(j.status))
				return fail(res, 409, 'conflict', 'This download is not active.');
			Object.assign(j, { status: 'cancelled', speed: null, eta: null, finishedAt: Date.now() });
		} else if (verb === 'retry') {
			if (!['failed', 'cancelled'].includes(j.status))
				return fail(res, 409, 'conflict', 'Only failed or cancelled downloads can be retried.');
			Object.assign(j, {
				status: 'queued',
				progress: 0,
				error: null,
				url: j.url.replace('fail', 'ok')
			});
		}
		emit('download', j);
		return send(res, 200, { download: j });
	}

	return fail(res, 404, 'not_found', `Mock has no route for ${m} ${a}.`);
}

/** PATCH /uploads/:id?offset=N with optional throttling and injected faults. */
async function patchChunk(req: IncomingMessage, res: ServerResponse, u: Upload, offset: number) {
	if (offset !== u.received) {
		req.resume();
		return fail(res, 409, 'conflict', String(u.received), { 'Upload-Offset': String(u.received) });
	}
	const fault = faults.shift();
	if (fault?.kind === 'conflict') {
		// The server "lost" the tail of the previous chunk (e.g. a crash before fsync).
		req.resume();
		u.received = Math.max(0, u.received - 1000);
		return fail(res, 409, 'conflict', String(u.received), { 'Upload-Offset': String(u.received) });
	}
	if (fault?.kind === 'status') {
		req.resume();
		return fail(res, fault.status, 'internal', fault.message ?? 'The server ran into a problem.');
	}
	let got = 0;
	const start = Date.now();
	for await (const c of req) {
		const n = (c as Buffer).length;
		if (fault?.kind === 'drop' && got + n >= fault.keep) {
			// Keep what "arrived" (like the real server does), then cut the connection.
			u.received += fault.keep;
			req.socket.destroy();
			return;
		}
		got += n;
		if (u.received + got > u.size)
			return fail(res, 400, 'bad_request', 'Writing past the end of the upload.');
		if (throttle > 0) {
			const ahead = (got / throttle) * 1000 - (Date.now() - start);
			if (ahead > 5) await new Promise((r) => setTimeout(r, ahead));
		}
	}
	u.received += got;
	return send(res, 200, { received: u.received });
}

createServer((req, res) => {
	handle(req, res).catch((e: unknown) => {
		console.error(e);
		if (!res.headersSent) fail(res, 500, 'internal', 'Mock crashed.');
	});
}).listen(PORT, '127.0.0.1', () => console.log(`mock server on http://127.0.0.1:${PORT}`));
