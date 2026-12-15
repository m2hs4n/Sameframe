import { api } from './client';
import type { ResolveResult } from './types';

/** POST /media/resolve — classify a URL (never fetches the host, except YouTube oEmbed). */
export const resolveMedia = (url: string, signal?: AbortSignal) =>
	api.post<ResolveResult>('/media/resolve', { url }, { signal });
