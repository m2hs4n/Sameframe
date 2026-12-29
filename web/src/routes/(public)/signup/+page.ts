import { redirect } from '@sveltejs/kit';
import { session } from '#lib/session.svelte.ts';
import { site } from '#lib/site.svelte.ts';
import type { PageLoad } from './$types';

// Sign-up exists in production mode only (PRODUCTION §3.1). `?demo=1` = came from "Try the demo":
// after the account exists, the demo room opens instead of the plans.
export const load: PageLoad = async ({ url }) => {
	await site.load();
	if (!site.production) redirect(307, '/login');
	const demo = url.searchParams.get('demo') === '1';
	const next = demo ? '/demo' : '/billing';
	const user = await session.ensure().catch(() => null);
	if (user?.guest) await session.endGuest();
	else if (user) redirect(307, next);
	return { demo, next };
};
