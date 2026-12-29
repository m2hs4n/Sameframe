import { error } from '@sveltejs/kit';
import { site } from '#lib/site.svelte.ts';
import type { PageLoad } from './$types';

// Plans and payments exist in hosted mode only (HOSTED §10.3).
export const load: PageLoad = async () => {
	await site.load();
	if (!site.hosted) error(404, { message: 'There is no such page.', code: 'not_found' });
};
