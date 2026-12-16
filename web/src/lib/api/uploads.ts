import { ApiError, api, buildUrl, seg, toApiError } from './client';
import type { CreateUploadBody, LibraryFile, UploadSession } from './types';

/** POST /uploads → 201. Needs canUpload. Too large → 413. */
export async function createUpload(
	body: CreateUploadBody,
	signal?: AbortSignal
): Promise<UploadSession> {
	return (await api.post<{ upload: UploadSession }>('/uploads', body, { signal })).upload;
}

/** GET /uploads/:id — ask how many bytes the server has (for resuming). */
export async function getUpload(id: string, signal?: AbortSignal): Promise<UploadSession> {
	return (await api.get<{ upload: UploadSession }>(`/uploads/${seg(id)}`, { signal })).upload;
}

/** POST /uploads/:id/complete → the new file (status "processing"). 409 if incomplete. */
export async function completeUpload(id: string): Promise<LibraryFile> {
	return (await api.post<{ file: LibraryFile }>(`/uploads/${seg(id)}/complete`)).file;
}

/** DELETE /uploads/:id → 204 */
export const cancelUpload = (id: string) => api.del(`/uploads/${seg(id)}`);

export type ChunkOptions = {
	signal?: AbortSignal;
	/** bytes of this chunk sent so far */
	onProgress?: (sent: number) => void;
};

/**
 * Offset reported by the server on a `409` from PATCH /uploads/:id
 * (`Upload-Offset` header, falling back to the number in `error.message`).
 */
export function conflictOffset(e: ApiError): number | null {
	const h = e.headers?.get('Upload-Offset');
	const n = Number(h ?? e.message.match(/\d+/)?.[0]);
	return Number.isFinite(n) ? n : null;
}

/** Abort a chunk when no upload progress (or response) arrived for this long. */
export const CHUNK_STALL_MS = 30_000;
const STALL_CHECK_MS = 5_000;

/**
 * PATCH /uploads/:id?offset=N with raw bytes. Resolves with the server's new `received`.
 * Uses XMLHttpRequest because fetch() cannot report upload progress.
 * A `409` rejects with an ApiError whose offset is available via `conflictOffset()`.
 *
 * A stall watchdog aborts the request when no progress event arrived for CHUNK_STALL_MS and
 * rejects with a `network` error, so the runner retries and resumes from the server's offset.
 * There is no total timeout: a large chunk on a slow link is fine as long as it moves.
 */
export function uploadChunk(
	id: string,
	offset: number,
	chunk: Blob,
	opts: ChunkOptions = {}
): Promise<number> {
	return new Promise((resolve, reject) => {
		if (opts.signal?.aborted) {
			reject(new ApiError(0, 'aborted', 'Upload was paused or cancelled.'));
			return;
		}
		const xhr = new XMLHttpRequest();
		xhr.open('PATCH', buildUrl(`/uploads/${seg(id)}`, { offset }));
		xhr.setRequestHeader('Content-Type', 'application/octet-stream');
		xhr.setRequestHeader('Accept', 'application/json');
		let lastActivity = Date.now();
		let stalled = false;
		xhr.upload.onprogress = (ev) => {
			lastActivity = Date.now();
			opts.onProgress?.(ev.loaded);
		};
		// All bytes sent: the response gets the same allowance.
		xhr.upload.onload = () => (lastActivity = Date.now());
		const watchdog = setInterval(() => {
			if (Date.now() - lastActivity > CHUNK_STALL_MS) {
				stalled = true;
				xhr.abort();
			}
		}, STALL_CHECK_MS);

		const onAbort = () => xhr.abort();
		opts.signal?.addEventListener('abort', onAbort, { once: true });
		const done = () => {
			clearInterval(watchdog);
			opts.signal?.removeEventListener('abort', onAbort);
		};

		xhr.onload = async () => {
			done();
			const headers = parseHeaders(xhr.getAllResponseHeaders());
			const res = new Response(xhr.status === 204 ? null : xhr.responseText, {
				status: xhr.status,
				headers
			});
			if (xhr.status >= 200 && xhr.status < 300) {
				try {
					resolve(((await res.json()) as { received: number }).received);
				} catch {
					reject(new ApiError(xhr.status, 'internal', 'Unexpected response from the server.'));
				}
				return;
			}
			reject(await toApiError(res));
		};
		xhr.onerror = () => {
			done();
			reject(new ApiError(0, 'network', 'Can’t reach the server. Check your connection.'));
		};
		xhr.onabort = () => {
			done();
			reject(
				stalled
					? new ApiError(0, 'network', 'The upload stalled.')
					: new ApiError(0, 'aborted', 'Upload was paused or cancelled.')
			);
		};
		xhr.send(chunk);
	});
}

function parseHeaders(raw: string): Headers {
	const h = new Headers();
	for (const line of raw.trim().split(/[\r\n]+/)) {
		const i = line.indexOf(':');
		if (i > 0) h.append(line.slice(0, i).trim(), line.slice(i + 1).trim());
	}
	return h;
}
