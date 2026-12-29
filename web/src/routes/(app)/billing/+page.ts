import { error } from '@sveltejs/kit';
import { site } from '#lib/site.svelte.ts';
import type { PageLoad } from './$types';

// Plans and payments exist in production mode only (PRODUCTION §10.3).
export const load: PageLoad = async () => {
	await site.load();
	if (!site.production) error(404, { message: 'There is no such page.', code: 'not_found' });
};
