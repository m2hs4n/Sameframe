import { requireUser } from '#lib/guard.ts';
import type { LayoutLoad } from './$types';

// Every page in (app) needs a signed-in user; anonymous visitors go to /login?next=…
export const load: LayoutLoad = async ({ url }) => {
	await requireUser(url);
};
