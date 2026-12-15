import { redirect } from '@sveltejs/kit';
import { session } from '#lib/session.svelte.ts';
import { safeNext } from '#lib/validate.ts';
import type { PageLoad } from './$types';

// Already signed in? Go straight to where the visitor was heading.
export const load: PageLoad = async ({ url }) => {
	const user = await session.ensure().catch(() => null);
	const next = safeNext(url.searchParams.get('next'));
	if (user) redirect(307, next);
	return { next };
};
