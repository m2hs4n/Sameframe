import { redirect } from '@sveltejs/kit';
import { account as accountApi } from '#lib/api';
import { decideGuestEntry, type GuestEntry } from '#lib/guest.ts';
import { session } from '#lib/session.svelte.ts';
import type { PageLoad } from './$types';

// A public room link (PRODUCTION §3.3, §12.2). Accounts go straight to the room; visitors type a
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
	// A guest session knows its own room (PRODUCTION §10.1 `guestRoomId`).
	const guestOfThisRoom =
		!!user?.guest && !!looked.lookup && user.guestRoomId === looked.lookup.room.id;
	const entry: GuestEntry = decideGuestEntry({
		user,
		lookup: looked.lookup,
		lookupError: looked.error,
		guestOfThisRoom
	});
	if (entry.kind === 'enter') redirect(307, `/room/${encodeURIComponent(entry.roomId)}`);
	return { token, entry };
};
