/* eslint-disable @typescript-eslint/require-await -- the fakes mirror an async transport */
import { describe, expect, it, vi } from 'vitest';
import { ApiError } from '../api/client';
import type { LibraryFile, UploadSession } from '../api/types';
import {
	MAX_ATTEMPTS,
	runUpload,
	settleRun,
	type RunHooks,
	type RunResult,
	type UploadTransport
} from './runner';

/* A fake server that follows PROTOCOL §2.7 and can be told to misbehave. */

type ChunkFault =
	/** Accept `keep` bytes of the chunk, then drop the connection. */
	| { kind: 'drop'; keep: number }
	/** Answer 409 with this offset in the Upload-Offset header (or no header). */
	| { kind: 'conflict'; header: boolean }
	| { kind: 'status'; status: number; message?: string }
	/** Hang until aborted (used for "pause during a chunk"). */
	| { kind: 'hang' };

function fakeServer(size: number, chunkSize = 10) {
	const s = {
		id: 'up1',
		received: 0,
		size,
		chunkSize,
		created: 0,
		completed: 0,
		deleted: false,
		calls: [] as string[],
		faults: [] as (ChunkFault | null)[],
		createFault: null as ApiError | null,
		statusFault: null as ApiError | null
	};
	const session = (): UploadSession => ({
		id: s.id,
		received: s.received,
		size: s.size,
		chunkSize: s.chunkSize
	});
	const transport: UploadTransport = {
		async create(body) {
			s.calls.push(`create ${body.name}`);
			if (s.createFault) throw s.createFault;
			s.created++;
			s.id = `up${s.created}`;
			s.received = 0;
			s.deleted = false;
			return session();
		},
		async status(id) {
			s.calls.push(`status ${id}`);
			if (s.statusFault) throw s.statusFault;
			if (s.deleted || id !== s.id) throw new ApiError(404, 'not_found', 'Upload not found.');
			return session();
		},
		chunk(id, offset, chunk, opts) {
			s.calls.push(`chunk ${offset}+${chunk.size}`);
			const fault = s.faults.shift() ?? null;
			return new Promise((resolve, reject) => {
				if (s.deleted || id !== s.id) {
					return reject(new ApiError(404, 'not_found', 'Upload not found.'));
				}
				if (fault?.kind === 'hang') {
					opts.signal?.addEventListener('abort', () =>
						reject(new ApiError(0, 'aborted', 'Upload was paused or cancelled.'))
					);
					opts.onProgress?.(Math.floor(chunk.size / 2));
					return;
				}
				if (offset !== s.received || fault?.kind === 'conflict') {
					const headers = new Headers();
					if (fault?.kind !== 'conflict' || fault.header) {
						headers.set('Upload-Offset', String(s.received));
					}
					return reject(
						new ApiError(409, 'conflict', `Offset mismatch: server has ${s.received}`, headers)
					);
				}
				if (fault?.kind === 'status') {
					return reject(new ApiError(fault.status, 'internal', fault.message ?? ''));
				}
				if (fault?.kind === 'drop') {
					s.received += fault.keep;
					opts.onProgress?.(fault.keep);
					return reject(new ApiError(0, 'network', 'Can’t reach the server.'));
				}
				if (offset + chunk.size > s.size) {
					return reject(new ApiError(400, 'bad_request', 'Writing past the end.'));
				}
				opts.onProgress?.(chunk.size);
				s.received += chunk.size;
				resolve(s.received);
			});
		},
		async complete(id) {
			s.calls.push(`complete ${id}`);
			if (s.received !== s.size) {
				throw new ApiError(409, 'conflict', `Upload incomplete: ${s.received} of ${s.size}`);
			}
			s.completed++;
			return { id: 'file1', name: 'movie.mp4', status: 'processing' } as LibraryFile;
		}
	};
	return { s, transport };
}

const bytes = (n: number) => new Blob([new Uint8Array(n).map((_, i) => i % 251)]);
const job = (size: number) => ({ file: bytes(size), name: 'movie.mp4', size, folderId: null });
const fresh = { uploadId: null, chunkSize: 0, received: 0 };

function hooks(extra: Partial<RunHooks> = {}): RunHooks & { sleeps: number[] } {
	const sleeps: number[] = [];
	return {
		sleeps,
		sleep: async (ms) => {
			sleeps.push(ms);
		},
		...extra
	};
}

describe('runUpload', () => {
	it('uploads all chunks in order and completes', async () => {
		const { s, transport } = fakeServer(35, 10);
		const progress: number[] = [];
		const h = hooks({ onProgress: (sent) => progress.push(sent) });
		const res = await runUpload(job(35), fresh, transport, h, new AbortController().signal);
		expect(res.kind).toBe('done');
		expect(s.calls).toEqual([
			'create movie.mp4',
			'chunk 0+10',
			'chunk 10+10',
			'chunk 20+10',
			'chunk 30+5',
			'complete up1'
		]);
		expect(Math.max(...progress)).toBe(35);
		expect(h.sleeps).toEqual([]);
	});

	it('completes an empty file without sending chunks', async () => {
		const { s, transport } = fakeServer(0, 10);
		const res = await runUpload(job(0), fresh, transport, hooks(), new AbortController().signal);
		expect(res.kind).toBe('done');
		expect(s.calls).toEqual(['create movie.mp4', 'complete up1']);
	});

	it('resumes from the server offset after a mid-chunk failure', async () => {
		const { s, transport } = fakeServer(30, 10);
		s.faults = [null, { kind: 'drop', keep: 4 }];
		const retries: number[] = [];
		const h = hooks({ onRetry: ({ attempt }) => retries.push(attempt) });
		const res = await runUpload(job(30), fresh, transport, h, new AbortController().signal);
		expect(res.kind).toBe('done');
		// After the drop the client asks the server (14 bytes) and continues from there.
		expect(s.calls).toEqual([
			'create movie.mp4',
			'chunk 0+10',
			'chunk 10+10',
			'status up1',
			'chunk 14+10',
			'chunk 24+6',
			'complete up1'
		]);
		expect(retries).toEqual([1]);
		expect(h.sleeps).toHaveLength(1);
	});

	it('backs off exponentially on repeated failures and resets after progress', async () => {
		const { s, transport } = fakeServer(20, 10);
		s.faults = [
			{ kind: 'status', status: 503 },
			{ kind: 'status', status: 502 },
			{ kind: 'status', status: 500 },
			null,
			{ kind: 'drop', keep: 0 }
		];
		const h = hooks();
		vi.spyOn(Math, 'random').mockReturnValue(0.5); // no jitter
		const res = await runUpload(job(20), fresh, transport, h, new AbortController().signal);
		vi.restoreAllMocks();
		expect(res.kind).toBe('done');
		expect(h.sleeps).toEqual([1000, 2000, 4000, 1000]);
	});

	it('gives up after too many failures without progress', async () => {
		const { s, transport } = fakeServer(20, 10);
		s.faults = Array.from({ length: 50 }, () => ({ kind: 'drop' as const, keep: 0 }));
		const h = hooks();
		const res = await runUpload(job(20), fresh, transport, h, new AbortController().signal);
		expect(res.kind).toBe('failed');
		expect(h.sleeps).toHaveLength(MAX_ATTEMPTS);
		if (res.kind === 'failed') expect(res.state.uploadId).toBe('up1');
	});

	it('recovers from an offset conflict using the Upload-Offset header', async () => {
		const { s, transport } = fakeServer(30, 10);
		// Another tab (or a lost response) moved the server ahead.
		const res1 = runUpload(
			job(30),
			{ uploadId: 'up1', chunkSize: 10, received: 0 },
			{
				...transport,
				status: async () => ({ id: 'up1', received: 0, size: 30, chunkSize: 10 })
			},
			hooks(),
			new AbortController().signal
		);
		s.received = 20;
		const res = await res1;
		expect(res.kind).toBe('done');
		expect(s.calls).toEqual(['chunk 0+10', 'chunk 20+10', 'complete up1']);
	});

	it('asks the server when a 409 has no offset header', async () => {
		const { s, transport } = fakeServer(20, 10);
		s.faults = [null, { kind: 'conflict', header: false }];
		const res = await runUpload(job(20), fresh, transport, hooks(), new AbortController().signal);
		expect(res.kind).toBe('done');
		// conflictOffset() falls back to the number in error.message ("server has 10")
		expect(s.calls).toEqual([
			'create movie.mp4',
			'chunk 0+10',
			'chunk 10+10',
			'chunk 10+10',
			'complete up1'
		]);
	});

	it('re-syncs when complete says the upload is incomplete', async () => {
		const { s, transport } = fakeServer(20, 10);
		let first = true;
		const t: UploadTransport = {
			...transport,
			async complete(id) {
				if (first) {
					first = false;
					s.received = 15; // server lost the tail (e.g. crash before fsync)
				}
				return transport.complete(id);
			}
		};
		const res = await runUpload(job(20), fresh, t, hooks(), new AbortController().signal);
		expect(res.kind).toBe('done');
		expect(s.calls.slice(-4)).toEqual(['complete up1', 'status up1', 'chunk 15+5', 'complete up1']);
	});

	it('pauses during a chunk and resumes from the server offset', async () => {
		const { s, transport } = fakeServer(30, 10);
		s.faults = [null, { kind: 'hang' }];
		const ctl = new AbortController();
		const progress: number[] = [];
		const running = runUpload(
			job(30),
			fresh,
			transport,
			hooks({
				onProgress: (sent) => {
					progress.push(sent);
					// pause once the second chunk is half-way
					if (sent === 15) ctl.abort();
				}
			}),
			ctl.signal
		);
		const paused = await running;
		expect(paused.kind).toBe('aborted');
		expect(paused.state).toEqual({ uploadId: 'up1', chunkSize: 10, received: 10 });

		const res = await runUpload(
			job(30),
			paused.state,
			transport,
			hooks(),
			new AbortController().signal
		);
		expect(res.kind).toBe('done');
		expect(s.calls.slice(-5)).toEqual([
			'chunk 10+10',
			'status up1',
			'chunk 10+10',
			'chunk 20+10',
			'complete up1'
		]);
	});

	it('stops immediately when cancelled while waiting to retry', async () => {
		const { s, transport } = fakeServer(30, 10);
		s.faults = [{ kind: 'drop', keep: 0 }];
		const ctl = new AbortController();
		const res = await runUpload(
			job(30),
			fresh,
			transport,
			hooks({
				sleep: (_ms, signal) =>
					new Promise((resolve) => {
						signal.addEventListener('abort', () => resolve());
						ctl.abort();
					})
			}),
			ctl.signal
		);
		expect(res.kind).toBe('aborted');
		expect(s.completed).toBe(0);
		expect(s.calls).toEqual(['create movie.mp4', 'chunk 0+10']);
	});

	it('does not start when already cancelled', async () => {
		const { s, transport } = fakeServer(30, 10);
		const ctl = new AbortController();
		ctl.abort();
		const res = await runUpload(job(30), fresh, transport, hooks(), ctl.signal);
		expect(res.kind).toBe('aborted');
		expect(s.calls).toEqual([]);
	});

	it('fails with a clear message when the file is too large', async () => {
		const { s, transport } = fakeServer(30, 10);
		s.createFault = new ApiError(413, 'too_large', 'Files may be at most 20 GB.');
		const res = await runUpload(job(30), fresh, transport, hooks(), new AbortController().signal);
		expect(res).toMatchObject({ kind: 'failed', message: 'Files may be at most 20 GB.' });
	});

	it('fails without retrying when uploads are forbidden', async () => {
		const { s, transport } = fakeServer(30, 10);
		s.createFault = new ApiError(403, 'forbidden', 'You are not allowed to upload files.');
		const h = hooks();
		const res = await runUpload(job(30), fresh, transport, h, new AbortController().signal);
		expect(res).toMatchObject({ kind: 'failed', message: 'You are not allowed to upload files.' });
		expect(h.sleeps).toEqual([]);
	});

	it('starts a new session once when the old one has expired', async () => {
		const { s, transport } = fakeServer(20, 10);
		s.deleted = true;
		const sessions: string[] = [];
		const res = await runUpload(
			job(20),
			{ uploadId: 'gone', chunkSize: 10, received: 10 },
			transport,
			hooks({ onSession: (x) => sessions.push(x.id) }),
			new AbortController().signal
		);
		expect(res.kind).toBe('done');
		expect(sessions).toEqual(['up1']);
		expect(s.calls).toEqual([
			'status gone',
			'create movie.mp4',
			'chunk 0+10',
			'chunk 10+10',
			'complete up1'
		]);
	});

	it('retries the create call after a network error', async () => {
		const { s, transport } = fakeServer(10, 10);
		let fail = true;
		const t: UploadTransport = {
			...transport,
			async create(body) {
				if (fail) {
					fail = false;
					throw new ApiError(0, 'network', 'offline');
				}
				return transport.create(body);
			}
		};
		const h = hooks();
		const res = await runUpload(job(10), fresh, t, h, new AbortController().signal);
		expect(res.kind).toBe('done');
		expect(h.sleeps).toHaveLength(1);
		expect(s.created).toBe(1);
	});

	it('passes the abort signal to create', async () => {
		const { transport } = fakeServer(10, 10);
		const signals: (AbortSignal | undefined)[] = [];
		const t: UploadTransport = {
			...transport,
			async create(body, signal) {
				signals.push(signal);
				return transport.create(body, signal);
			}
		};
		const ctl = new AbortController();
		await runUpload(job(10), fresh, t, hooks(), ctl.signal);
		expect(signals).toEqual([ctl.signal]);
	});

	it('stops when create is aborted (pause / cancel while creating)', async () => {
		const { s, transport } = fakeServer(30, 10);
		const ctl = new AbortController();
		const t: UploadTransport = {
			...transport,
			create: (_body, signal) =>
				new Promise((_resolve, reject) => {
					signal?.addEventListener('abort', () =>
						reject(new ApiError(0, 'aborted', 'Request was cancelled.'))
					);
				})
		};
		const sessions: string[] = [];
		const running = runUpload(
			job(30),
			fresh,
			t,
			hooks({ onSession: (x) => sessions.push(x.id) }),
			ctl.signal
		);
		ctl.abort();
		const res = await running;
		expect(res).toEqual({ kind: 'aborted', state: fresh });
		expect(sessions).toEqual([]);
		expect(s.calls).toEqual([]);
	});

	it('does not adopt a session created after the abort', async () => {
		const { s, transport } = fakeServer(30, 10);
		const ctl = new AbortController();
		const t: UploadTransport = {
			...transport,
			async create(body) {
				// The response arrives just after the user pressed Pause / Cancel.
				const session = await transport.create(body);
				ctl.abort();
				return session;
			}
		};
		const sessions: string[] = [];
		const res = await runUpload(
			job(30),
			fresh,
			t,
			hooks({ onSession: (x) => sessions.push(x.id) }),
			ctl.signal
		);
		expect(res.kind).toBe('aborted');
		expect(res.state.uploadId).toBe('up1');
		expect(sessions).toEqual([]);
		expect(s.calls).toEqual(['create movie.mp4']);
		// …so the queue deletes it instead of remembering it.
		expect(settleRun(res, { current: true, removed: false, uploadId: null })).toEqual({
			apply: true,
			discard: 'up1'
		});
	});
});

describe('settleRun', () => {
	const state = (uploadId: string | null) => ({ uploadId, chunkSize: 10, received: 10 });
	const aborted = (uploadId: string | null): RunResult => ({
		kind: 'aborted',
		state: state(uploadId)
	});

	it('applies a paused run that owns the task’s session', () => {
		expect(settleRun(aborted('up1'), { current: true, removed: false, uploadId: 'up1' })).toEqual({
			apply: true,
			discard: null
		});
	});

	it('ignores a run superseded by Pause → Resume and deletes its late session', () => {
		// The new run is still creating its own session…
		expect(settleRun(aborted('up1'), { current: false, removed: false, uploadId: null })).toEqual({
			apply: false,
			discard: 'up1'
		});
		// …or already has one.
		expect(settleRun(aborted('up1'), { current: false, removed: false, uploadId: 'up2' })).toEqual({
			apply: false,
			discard: 'up1'
		});
		// The old run's create was aborted in flight: nothing to clean up.
		expect(settleRun(aborted(null), { current: false, removed: false, uploadId: null })).toEqual({
			apply: false,
			discard: null
		});
	});

	it('deletes a session created after Cancel (the row is gone)', () => {
		expect(settleRun(aborted('up1'), { current: true, removed: true, uploadId: null })).toEqual({
			apply: false,
			discard: 'up1'
		});
		// An adopted session was already deleted by cancel() itself.
		expect(settleRun(aborted('up1'), { current: true, removed: true, uploadId: 'up1' })).toEqual({
			apply: false,
			discard: null
		});
	});

	it('never discards a finished upload', () => {
		const done: RunResult = {
			kind: 'done',
			file: { id: 'f' } as LibraryFile,
			state: state('up1')
		};
		expect(settleRun(done, { current: true, removed: false, uploadId: null })).toEqual({
			apply: true,
			discard: null
		});
	});
});
