import { api, seg } from './client';
import type { CreateDownloadBody, DownloadJob, DownloadProbe } from './types';

/** GET /downloads → newest first. Non-admins see only their own jobs. */
export async function listDownloads(signal?: AbortSignal): Promise<DownloadJob[]> {
	return (await api.get<{ downloads: DownloadJob[] }>('/downloads', { signal })).downloads;
}

/** POST /downloads/probe (up to 30 s). Unsupported → 400. */
export const probeDownload = (url: string, signal?: AbortSignal) =>
	api.post<DownloadProbe>('/downloads/probe', { url }, { signal });

/** POST /downloads → 201. hold → "held"; future startAt → "scheduled"; else "queued". */
export async function createDownload(body: CreateDownloadBody): Promise<DownloadJob> {
	return (await api.post<{ download: DownloadJob }>('/downloads', body)).download;
}

async function action(id: string, verb: 'start' | 'cancel' | 'retry'): Promise<DownloadJob> {
	return (await api.post<{ download: DownloadJob }>(`/downloads/${seg(id)}/${verb}`)).download;
}

/** held / scheduled → queued */
export const startDownload = (id: string) => action(id, 'start');
/** any active state → cancelled */
export const cancelDownload = (id: string) => action(id, 'cancel');
/** failed / cancelled → queued */
export const retryDownload = (id: string) => action(id, 'retry');

/** DELETE /downloads/:id → 204 (removes the job record, not the file) */
export const removeDownload = (id: string) => api.del(`/downloads/${seg(id)}`);
