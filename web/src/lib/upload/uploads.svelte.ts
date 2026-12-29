/**
 * The app-wide upload queue (DESIGN §5.4). A module singleton, so uploads keep running
 * while the user moves between pages; the tray (`UploadTray.svelte`) is only a view.
 *
 * - three files at a time, chunks sequential per file (`runner.ts`)
 * - Pause / Resume / Cancel / Retry per file and for all
 * - smoothed speed and ETA
 * - survives a reload: open sessions are remembered in localStorage; picking the same file
 *   again (or "Resume" on the interrupted row) continues from the server's offset
 * - warns before the tab closes while uploads run
 */
import { isApiError } from '../api/client';
import * as uploadsApi from '../api/uploads';
import type { LibraryFile, UploadSession } from '../api/types';
import { SpeedMeter, etaSeconds, fileFingerprint } from './plan';
import { runUpload, settleRun, type RunResult, type UploadTransport } from './runner';

export const PARALLEL_UPLOADS = 3;
/** Sessions older than this are dropped from the resume list (server deletes them at 24 h). */
const RESUME_MAX_AGE = 23 * 3600_000;

export type UploadStatus =
	'queued' | 'uploading' | 'retrying' | 'finishing' | 'paused' | 'interrupted' | 'done' | 'failed';

/** Statuses in which a runner is working on the task. */
const LIVE: UploadStatus[] = ['uploading', 'retrying', 'finishing'];

type Stored = {
	fp: string;
	uploadId: string;
	name: string;
	size: number;
	lastModified: number;
	folderId: string | null;
	folderName: string;
	chunkSize: number;
	createdAt: number;
};

let nextKey = 1;

export class UploadTask {
	readonly key = `u${nextKey++}`;
	readonly name: string;
	readonly size: number;
	readonly lastModified: number;
	readonly folderId: string | null;
	/** Display name of the target folder ("Library" for the root). */
	readonly folderName: string;
	readonly fingerprint: string;

	file = $state.raw<File | null>(null);
	status = $state<UploadStatus>('queued');
	/** Bytes on the server plus bytes of the chunk in flight. */
	sent = $state(0);
	/** Smoothed bytes/s while uploading. */
	speed = $state<number | null>(null);
	/** Permanent error (status `failed`). */
	error = $state<string | null>(null);
	/** The error is a plan limit: the row offers the plans. */
	planLimit = $state(false);
	/** Cause of the current retry wait, e.g. "Connection lost.". */
	notice = $state<string | null>(null);
	/** Epoch ms of the next retry (status `retrying`). */
	retryAt = $state<number | null>(null);
	/** The library file, once complete. */
	result = $state.raw<LibraryFile | null>(null);

	uploadId: string | null = null;
	chunkSize = 0;
	confirmed = 0;
	controller: AbortController | null = null;
	readonly meter = new SpeedMeter();

	constructor(init: {
		name: string;
		size: number;
		lastModified: number;
		folderId: string | null;
		folderName: string;
		file?: File | null;
	}) {
		this.name = init.name;
		this.size = init.size;
		this.lastModified = init.lastModified;
		this.folderId = init.folderId;
		this.folderName = init.folderName;
		this.file = init.file ?? null;
		this.fingerprint = fileFingerprint(init, init.folderId);
	}

	get progress(): number {
		if (this.status === 'done') return 1;
		return this.size > 0 ? Math.min(1, this.sent / this.size) : 0;
	}

	get eta(): number | null {
		return this.status === 'uploading' ? etaSeconds(this.size - this.sent, this.speed) : null;
	}

	get live(): boolean {
		return LIVE.includes(this.status);
	}

	/** Still has work to do (counts for the "leave page?" warning). */
	get pending(): boolean {
		return this.live || this.status === 'queued';
	}

	get canPause(): boolean {
		return this.status === 'queued' || this.status === 'uploading' || this.status === 'retrying';
	}
}

const transport: UploadTransport = {
	create: (body, signal) => uploadsApi.createUpload(body, signal),
	status: (id, signal) => uploadsApi.getUpload(id, signal),
	chunk: (id, offset, chunk, opts) => uploadsApi.uploadChunk(id, offset, chunk, opts),
	complete: (id) => uploadsApi.completeUpload(id)
};

/** Waits `ms`, but wakes up early when the browser comes back online. */
function sleep(ms: number, signal: AbortSignal): Promise<void> {
	return new Promise((resolve) => {
		const done = () => {
			clearTimeout(timer);
			window.removeEventListener('online', done);
			signal.removeEventListener('abort', done);
			resolve();
		};
		const timer = setTimeout(done, ms);
		window.addEventListener('online', done);
		signal.addEventListener('abort', done);
	});
}

export type AddTarget = { id: string | null; name: string };
export type AddResult = { added: number; duplicates: string[] };

class UploadManager {
	tasks = $state<UploadTask[]>([]);
	/** Whether the tray is expanded. */
	expanded = $state(true);

	#userId: string | null = null;
	#listeners = new Set<(file: LibraryFile) => void>();
	#unloadHooked = false;
	#ticker: ReturnType<typeof setInterval> | null = null;

	/* ---------------------------------------------------------------- summary ------- */

	get pending(): UploadTask[] {
		return this.tasks.filter((t) => t.pending);
	}

	get summary() {
		let total = 0;
		let sent = 0;
		let speed = 0;
		let active = 0;
		let done = 0;
		let failed = 0;
		let paused = 0;
		let interrupted = 0;
		for (const t of this.tasks) {
			if (t.status === 'done') done++;
			else if (t.status === 'failed') failed++;
			else if (t.status === 'paused') paused++;
			else if (t.status === 'interrupted') interrupted++;
			if (t.pending) {
				active++;
				total += t.size;
				sent += t.sent;
				speed += t.speed ?? 0;
			}
		}
		return {
			count: this.tasks.length,
			active,
			done,
			failed,
			paused,
			interrupted,
			progress: total > 0 ? sent / total : active ? 0 : 1,
			speed: active ? speed : null,
			eta: active ? etaSeconds(total - sent, speed || null) : null
		};
	}

	/* ---------------------------------------------------------------- lifecycle ----- */

	/**
	 * Bind to the signed-in user and restore interrupted sessions from a previous visit.
	 * Called by the tray when it mounts. Switching users drops the other user's queue.
	 */
	attach(userId: string) {
		if (this.#userId === userId) return;
		if (this.#userId !== null) {
			for (const t of this.tasks) t.controller?.abort();
			this.tasks = [];
		}
		this.#userId = userId;
		void this.#restore();
	}

	/** Called with every file that finished uploading (status "processing"). */
	onUploaded(fn: (file: LibraryFile) => void): () => void {
		this.#listeners.add(fn);
		return () => this.#listeners.delete(fn);
	}

	/* ---------------------------------------------------------------- actions ------- */

	add(files: Iterable<File>, target: AddTarget): AddResult {
		const duplicates: string[] = [];
		let added = 0;
		for (const file of files) {
			const fp = fileFingerprint(file, target.id);
			const existing = this.tasks.find((t) => t.fingerprint === fp);
			if (existing && existing.status === 'interrupted') {
				this.#attachFile(existing, file);
				added++;
				continue;
			}
			if (existing && existing.status !== 'done' && existing.status !== 'failed') {
				duplicates.push(file.name);
				continue;
			}
			if (existing) this.remove(existing);
			const stored = this.#stored().find((s) => s.fp === fp);
			const task = new UploadTask({
				name: file.name,
				size: file.size,
				lastModified: file.lastModified,
				folderId: target.id,
				folderName: target.name,
				file
			});
			if (stored) {
				task.uploadId = stored.uploadId;
				task.chunkSize = stored.chunkSize;
			}
			this.tasks.push(task);
			added++;
		}
		if (added) {
			this.expanded = true;
			this.#hookUnload();
			this.#pump();
		}
		return { added, duplicates };
	}

	/** Give an interrupted row (after a reload) its file back. False if it doesn't match. */
	resumeWith(task: UploadTask, file: File): boolean {
		if (file.name !== task.name || file.size !== task.size) return false;
		this.#attachFile(task, file);
		this.#pump();
		return true;
	}

	pause(task: UploadTask) {
		if (!task.canPause) return;
		const wasLive = task.live;
		task.status = 'paused';
		task.notice = null;
		task.retryAt = null;
		task.speed = null;
		if (wasLive) task.controller?.abort();
		this.#pump();
	}

	resume(task: UploadTask) {
		if (task.status !== 'paused' && task.status !== 'failed') return;
		if (!task.file) {
			task.status = 'interrupted';
			return;
		}
		task.status = 'queued';
		task.error = null;
		this.#pump();
	}

	/** Stop and forget the upload; the server-side session is deleted. */
	cancel(task: UploadTask) {
		task.controller?.abort();
		if (task.uploadId && task.status !== 'done') {
			uploadsApi.cancelUpload(task.uploadId).catch(() => {
				/* stale sessions expire on the server anyway */
			});
		}
		this.#forget(task);
		this.tasks = this.tasks.filter((t) => t !== task);
		this.#pump();
	}

	/** Remove a finished/failed row from the tray. */
	remove(task: UploadTask) {
		if (task.live || task.status === 'queued' || task.status === 'paused') {
			return this.cancel(task);
		}
		if (task.status === 'interrupted') return this.cancel(task);
		this.tasks = this.tasks.filter((t) => t !== task);
	}

	pauseAll() {
		for (const t of this.tasks) this.pause(t);
	}

	resumeAll() {
		for (const t of this.tasks) if (t.status === 'paused') this.resume(t);
	}

	clearFinished() {
		this.tasks = this.tasks.filter((t) => t.status !== 'done' && t.status !== 'failed');
	}

	/* ---------------------------------------------------------------- engine -------- */

	#pump() {
		let running = this.tasks.filter((t) => t.live).length;
		for (const t of this.tasks) {
			if (running >= PARALLEL_UPLOADS) break;
			if (t.status === 'queued' && t.file) {
				void this.#run(t);
				running++;
			}
		}
		this.#updateTicker();
	}

	async #run(task: UploadTask) {
		const file = task.file!;
		const ctl = new AbortController();
		task.controller = ctl;
		task.status = 'uploading';
		task.error = null;
		task.notice = null;
		task.meter.rebase();

		let result: RunResult;
		try {
			result = await runUpload(
				{ file, name: task.name, size: task.size, folderId: task.folderId },
				{ uploadId: task.uploadId, chunkSize: task.chunkSize, received: task.confirmed },
				transport,
				{
					sleep,
					onSession: (s) => {
						if (!ctl.signal.aborted && task.controller === ctl) this.#remember(task, s);
					},
					onProgress: (sent, confirmed) => {
						task.sent = sent;
						task.confirmed = confirmed;
						task.speed = task.meter.sample(sent, performance.now());
					},
					onRetry: ({ delay, message }) => {
						if (ctl.signal.aborted) return;
						task.status = 'retrying';
						task.notice = message;
						task.retryAt = Date.now() + delay;
						task.speed = null;
						task.meter.reset();
					},
					onResume: () => {
						if (ctl.signal.aborted) return;
						task.status = 'uploading';
						task.notice = null;
						task.retryAt = null;
						task.meter.rebase();
					},
					onFinishing: () => {
						if (ctl.signal.aborted) return;
						task.status = 'finishing';
						task.speed = null;
					}
				},
				ctl.signal
			);
		} catch (e) {
			result = {
				kind: 'failed',
				message: e instanceof Error ? e.message : 'Upload failed.',
				state: { uploadId: task.uploadId, chunkSize: task.chunkSize, received: task.confirmed }
			};
		}
		const { apply, discard } = settleRun(result, {
			current: task.controller === ctl,
			removed: !this.tasks.includes(task),
			uploadId: task.uploadId
		});
		if (discard) {
			uploadsApi.cancelUpload(discard).catch(() => {
				/* expires on the server anyway */
			});
		}
		// Superseded by a newer run (Pause → Resume during `create`) or cancelled: hands off.
		if (!apply) {
			this.#pump();
			return;
		}
		task.controller = null;

		if (!discard) task.uploadId = result.state.uploadId;
		task.chunkSize = result.state.chunkSize;
		task.confirmed = result.state.received;
		task.retryAt = null;
		task.notice = null;

		// Paused: the user's action already set the status.
		if (result.kind === 'aborted') {
			if (task.live) task.status = 'paused';
			task.sent = task.confirmed;
			this.#pump();
			return;
		}

		if (result.kind === 'done') {
			task.status = 'done';
			task.sent = task.size;
			task.speed = null;
			task.result = result.file;
			this.#forget(task);
			for (const fn of this.#listeners) fn(result.file);
		} else {
			task.status = 'failed';
			task.error = result.message;
			task.planLimit = !!result.planLimit;
			task.speed = null;
			task.sent = task.confirmed;
		}
		this.#pump();
	}

	/** Re-sample speeds once a second so a stalled transfer decays towards 0. */
	#updateTicker() {
		const any = this.tasks.some((t) => t.status === 'uploading');
		if (any && !this.#ticker) {
			this.#ticker = setInterval(() => {
				const now = performance.now();
				for (const t of this.tasks) {
					if (t.status === 'uploading') t.speed = t.meter.sample(t.sent, now);
				}
				if (!this.tasks.some((t) => t.status === 'uploading')) this.#updateTicker();
			}, 1000);
		} else if (!any && this.#ticker) {
			clearInterval(this.#ticker);
			this.#ticker = null;
		}
	}

	#attachFile(task: UploadTask, file: File) {
		task.file = file;
		task.status = 'queued';
		task.error = null;
		this.expanded = true;
		this.#hookUnload();
	}

	#hookUnload() {
		if (this.#unloadHooked || typeof window === 'undefined') return;
		this.#unloadHooked = true;
		window.addEventListener('beforeunload', (e) => {
			if (this.tasks.some((t) => t.pending)) {
				e.preventDefault();
				// Legacy browsers need returnValue set.
				e.returnValue = '';
			}
		});
	}

	/* ---------------------------------------------------------------- persistence --- */

	get #storageKey() {
		return `sameframe.uploads.${this.#userId ?? 'anon'}`;
	}

	#stored(): Stored[] {
		try {
			const raw = localStorage.getItem(this.#storageKey);
			const list = raw ? (JSON.parse(raw) as Stored[]) : [];
			const cutoff = Date.now() - RESUME_MAX_AGE;
			return Array.isArray(list) ? list.filter((s) => s && s.createdAt > cutoff) : [];
		} catch {
			return [];
		}
	}

	#save(list: Stored[]) {
		try {
			if (list.length) localStorage.setItem(this.#storageKey, JSON.stringify(list));
			else localStorage.removeItem(this.#storageKey);
		} catch {
			/* storage full or disabled: resuming after reload just won't be offered */
		}
	}

	#remember(task: UploadTask, s: UploadSession) {
		task.uploadId = s.id;
		task.chunkSize = s.chunkSize;
		const list = this.#stored().filter((x) => x.fp !== task.fingerprint);
		list.push({
			fp: task.fingerprint,
			uploadId: s.id,
			name: task.name,
			size: task.size,
			lastModified: task.lastModified,
			folderId: task.folderId,
			folderName: task.folderName,
			chunkSize: s.chunkSize,
			createdAt: Date.now()
		});
		this.#save(list);
	}

	#forget(task: UploadTask) {
		const list = this.#stored();
		const next = list.filter((x) => x.fp !== task.fingerprint);
		if (next.length !== list.length) this.#save(next);
	}

	async #restore() {
		const stored = this.#stored();
		this.#save(stored); // drops expired entries
		for (const s of stored) {
			if (this.tasks.some((t) => t.fingerprint === s.fp)) continue;
			const task = new UploadTask(s);
			task.uploadId = s.uploadId;
			task.chunkSize = s.chunkSize;
			task.status = 'interrupted';
			this.tasks.push(task);
		}
		// Ask the server how far each one got (and drop the ones it no longer knows).
		await Promise.all(
			this.tasks
				.filter((t) => t.status === 'interrupted' && t.uploadId)
				.map(async (t) => {
					try {
						const s = await uploadsApi.getUpload(t.uploadId!);
						t.confirmed = t.sent = s.received;
					} catch (e) {
						if (isApiError(e) && (e.status === 404 || e.status === 403)) {
							this.#forget(t);
							this.tasks = this.tasks.filter((x) => x !== t);
						}
					}
				})
		);
		if (this.tasks.some((t) => t.status === 'interrupted')) this.expanded = true;
	}
}

export const uploads = new UploadManager();
