/**
 * Drives ONE resumable upload to the end (PROTOCOL §2.7): create → PATCH chunks in order →
 * complete. Network failures are retried with backoff and resume from the offset the server
 * reports; a `409` jumps to the server's offset; a vanished session is recreated once.
 *
 * All I/O goes through an injected transport and `sleep`, so the whole state machine is
 * unit-tested without a network (runner.spec.ts).
 */
import type { CreateUploadBody, LibraryFile, UploadSession } from '../api/types';
import { backoffDelay, classifyError, nextChunk } from './plan';

export interface UploadTransport {
	create(body: CreateUploadBody, signal?: AbortSignal): Promise<UploadSession>;
	status(id: string, signal?: AbortSignal): Promise<UploadSession>;
	chunk(
		id: string,
		offset: number,
		chunk: Blob,
		opts: { signal?: AbortSignal; onProgress?: (sent: number) => void }
	): Promise<number>;
	complete(id: string): Promise<LibraryFile>;
}

export type UploadJob = {
	file: Blob;
	name: string;
	size: number;
	folderId: string | null;
};

/** What the client knows about the server-side session. */
export type RunState = { uploadId: string | null; chunkSize: number; received: number };

export type RunHooks = {
	/** A session was created (or recreated): remember it for resuming after a reload. */
	onSession?: (session: UploadSession) => void;
	/** `sent` = confirmed bytes + bytes of the in-flight chunk; `confirmed` = server's offset. */
	onProgress?: (sent: number, confirmed: number) => void;
	/** About to wait `delay` ms before attempt number `attempt`. */
	onRetry?: (info: { attempt: number; delay: number; message: string }) => void;
	/** Back to uploading after a retry wait. */
	onResume?: () => void;
	/** All bytes are on the server; `complete` is running. */
	onFinishing?: () => void;
	/** Resolves after `ms`, or early (e.g. when the browser comes back online). Must reject
	 *  or resolve promptly when `signal` aborts. */
	sleep: (ms: number, signal: AbortSignal) => Promise<void>;
};

export type RunResult =
	| { kind: 'done'; file: LibraryFile; state: RunState }
	/** `state.uploadId` may name a session created after the abort and never reported
	 *  through `onSession`; see `settleRun()`. */
	| { kind: 'aborted'; state: RunState }
	| { kind: 'failed'; message: string; planLimit?: true; state: RunState };

/** Consecutive failed attempts (without any progress in between) before giving up. */
export const MAX_ATTEMPTS = 10;
/** Consecutive offset conflicts tolerated before backing off like a network error. */
const MAX_CONFLICTS = 3;

export async function runUpload(
	job: UploadJob,
	initial: RunState,
	t: UploadTransport,
	hooks: RunHooks,
	signal: AbortSignal
): Promise<RunResult> {
	const state: RunState = { ...initial };
	// Resuming a known session: ask the server where it stands first.
	let needSync = state.uploadId !== null;
	let attempt = 0;
	let conflicts = 0;
	let recreated = false;
	let completing = false;
	const snapshot = () => ({ ...state });

	while (true) {
		if (signal.aborted) return { kind: 'aborted', state: snapshot() };
		try {
			if (state.uploadId === null) {
				const s = await t.create(
					{ name: job.name, size: job.size, folderId: job.folderId },
					signal
				);
				state.uploadId = s.id;
				state.chunkSize = s.chunkSize;
				state.received = s.received;
				// Paused / cancelled while creating: the caller must not adopt this session.
				if (signal.aborted) return { kind: 'aborted', state: snapshot() };
				hooks.onSession?.(s);
				needSync = false;
			} else if (needSync) {
				const s = await t.status(state.uploadId, signal);
				state.received = s.received;
				if (s.chunkSize > 0) state.chunkSize = s.chunkSize;
				needSync = false;
			}
			if (signal.aborted) return { kind: 'aborted', state: snapshot() };
			hooks.onProgress?.(state.received, state.received);

			const range = nextChunk(state.received, job.size, state.chunkSize);
			if (!range) {
				hooks.onFinishing?.();
				completing = true;
				const file = await t.complete(state.uploadId);
				return { kind: 'done', file, state: snapshot() };
			}

			const id = state.uploadId;
			const base = state.received;
			const received = await t.chunk(id, range.start, job.file.slice(range.start, range.end), {
				signal,
				onProgress: (n) =>
					hooks.onProgress?.(range.start + Math.min(n, range.end - range.start), base)
			});
			if (received > state.received) {
				attempt = 0;
				conflicts = 0;
			}
			state.received = received;
		} catch (e) {
			const duringComplete = completing;
			completing = false;
			if (signal.aborted) return { kind: 'aborted', state: snapshot() };
			const action = classifyError(e);
			switch (action.kind) {
				case 'aborted':
					return { kind: 'aborted', state: snapshot() };

				case 'fatal':
					return {
						kind: 'failed',
						message: action.message,
						...(action.planLimit ? { planLimit: true as const } : {}),
						state: snapshot()
					};

				case 'missing':
					if (state.uploadId === null || recreated) {
						return {
							kind: 'failed',
							message: 'The server lost this upload. Remove it and upload the file again.',
							state: snapshot()
						};
					}
					// Expired or wiped: start over with a fresh session (once).
					recreated = true;
					state.uploadId = null;
					state.received = 0;
					continue;

				case 'conflict':
					conflicts++;
					if (conflicts <= MAX_CONFLICTS) {
						// A 409 from `complete` means "not all bytes arrived": ask for the offset.
						if (
							!duringComplete &&
							action.offset !== null &&
							action.offset >= 0 &&
							action.offset <= job.size
						) {
							state.received = action.offset;
						} else {
							needSync = true;
						}
						continue;
					}
					// The offsets keep disagreeing: slow down and re-sync like after a drop.
					conflicts = 0;
					if (!(await wait('The server and browser disagree on progress.'))) {
						return { kind: 'aborted', state: snapshot() };
					}
					continue;

				case 'retry':
					if (!(await wait(action.message))) return { kind: 'aborted', state: snapshot() };
					if (attempt > MAX_ATTEMPTS) {
						return {
							kind: 'failed',
							message: 'Can’t reach the server. Check your connection and resume.',
							state: snapshot()
						};
					}
					continue;
			}
		}
	}

	/** Backoff before the next attempt. False when aborted while waiting. */
	async function wait(message: string): Promise<boolean> {
		attempt++;
		if (attempt > MAX_ATTEMPTS) return true;
		const delay = backoffDelay(attempt);
		hooks.onRetry?.({ attempt, delay, message });
		try {
			await hooks.sleep(delay, signal);
		} catch {
			/* aborted */
		}
		if (signal.aborted) return false;
		// Whatever reached the server before the failure counts: ask for its offset.
		needSync = state.uploadId !== null;
		hooks.onResume?.();
		return true;
	}
}

/**
 * How the upload queue settles a finished run (uploads.svelte.ts).
 *
 * - `apply`: the result belongs to the task's current run and the task still exists. A run
 *   that was paused and superseded by a newer one (Pause → Resume while it was still
 *   creating its session), or whose task was cancelled, must not touch the task.
 * - `discard`: a session this run created but the task never adopted (created after the
 *   abort): delete it on the server so it doesn't linger.
 */
export function settleRun(
	result: RunResult,
	task: { current: boolean; removed: boolean; uploadId: string | null }
): { apply: boolean; discard: string | null } {
	const id = result.state.uploadId;
	const orphan = result.kind !== 'done' && id !== null && id !== task.uploadId;
	return { apply: task.current && !task.removed, discard: orphan ? id : null };
}
