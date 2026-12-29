import { api, seg } from './client';
import type { LegalDoc, LegalText, SiteInfo } from './types';

/** GET /site (public, both modes): mode, name, texts, plans (PRODUCTION §8). */
export const getSite = (signal?: AbortSignal) =>
	api.get<SiteInfo>('/site', { auth: false, signal });

/** GET /site/legal/:doc (public) → the plain text; 404 when the operator wrote none. */
export async function legal(doc: LegalDoc, signal?: AbortSignal): Promise<string> {
	return (await api.get<LegalText>(`/site/legal/${seg(doc)}`, { auth: false, signal })).text;
}
