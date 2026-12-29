import { redirect } from '@sveltejs/kit';
import { account as accountApi, rooms } from '#lib/api';
import { decideGuestEntry, type GuestEntry } from '#lib/guest.ts';
import { session } from '#lib/session.svelte.ts';
import type { PageLoad } from './$types';

// A public room link (HOSTED §3.3, §12.2). Accounts go straight to the room; visitors type a
// name; a full room or a dead link say so.
export const load: PageLoad = async ({ params }) => {
	const token = params.token;
	const [user, looked] = await Promise.all([
		session.ensure().catch(() => null),
		accountApi
			.lookupGuestLink(token)
			.then((lookup) => ({ lookup, error: null as unknown }))
			.catch((error: unknown) => ({ lookup: null, error }))
	]);
	let guestOfThisRoom = false;
	if (user?.guest && looked.lookup) {
		// A guest session can read its own room only (HOSTED §3.3).
		guestOfThisRoom = await rooms
			.getRoom(looked.lookup.room.id)
			.then(() => true)
			.catch(() => false);
	}
	const entry: GuestEntry = decideGuestEntry({
		user,
		lookup: looked.lookup,
		lookupError: looked.error,
		guestOfThisRoom
	});
	if (entry.kind === 'enter') redirect(307, `/room/${encodeURIComponent(entry.roomId)}`);
	return { token, entry };
};
