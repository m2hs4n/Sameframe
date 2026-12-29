import { error } from '@sveltejs/kit';
import { ApiError, site as siteApi, type LegalDoc } from '#lib/api';

/** Loads a legal page's text (PRODUCTION §8, §12.2); none written → the 404 page. */
export async function loadLegal(doc: LegalDoc) {
	try {
		return { doc, text: await siteApi.legal(doc) };
	} catch (e) {
		if (e instanceof ApiError && e.status === 404) {
			error(404, { message: 'This page has not been written.', code: 'not_found' });
		}
		error(503, {
			message: e instanceof ApiError ? e.message : 'Can’t reach the server.',
			code: 'network'
		});
	}
}
