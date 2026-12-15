import { requireUser } from '#lib/guard.ts';
import type { LayoutLoad } from './$types';

// The room is full-bleed and has no app shell (DESIGN §6), but still needs a signed-in user.
export const load: LayoutLoad = async ({ url }) => {
	await requireUser(url);
};
