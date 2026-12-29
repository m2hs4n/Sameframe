/**
 * What `/g/{token}` shows (PRODUCTION §3.3, §12.2). Pure: the page gathers the facts, this decides.
 */
import { ApiError } from './api/client';
import type { GuestLookup, User } from './api/types';

export type GuestEntry =
	/** go to the room (a signed-in account, or a guest of this very room) */
	| { kind: 'enter'; roomId: string }
	/** ask for a name */
	| { kind: 'form'; room: GuestLookup['room'] }
	/** every seat is taken */
	| { kind: 'full'; room: GuestLookup['room'] }
	/** unknown token, link reset or switched off */
	| { kind: 'dead' }
	/** the server could not be asked */
	| { kind: 'error'; message: string };

export type GuestFacts = {
	user: User | null;
	lookup: GuestLookup | null;
	lookupError: unknown;
	/** for a guest session: whether it belongs to this link's room */
	guestOfThisRoom?: boolean;
};

export function decideGuestEntry(f: GuestFacts): GuestEntry {
	if (!f.lookup) {
		if (
			f.lookupError instanceof ApiError &&
			(f.lookupError.status === 404 || f.lookupError.status === 410)
		) {
			return { kind: 'dead' };
		}
		return {
			kind: 'error',
			message:
				f.lookupError instanceof ApiError
					? f.lookupError.message
					: 'Can’t reach the server. Check your connection and try again.'
		};
	}
	const room = f.lookup.room;
	// An account never needs the guest form: the room decides about seats and bans itself.
	if (f.user && !f.user.guest) return { kind: 'enter', roomId: room.id };
	if (f.user?.guest && f.guestOfThisRoom) return { kind: 'enter', roomId: room.id };
	if (f.lookup.full) return { kind: 'full', room };
	return { kind: 'form', room };
}

/** After `POST /guest/:token` failed: a full room or a dead link become their states. */
export function guestJoinFailure(e: unknown, room: GuestLookup['room']): GuestEntry | null {
	if (!(e instanceof ApiError)) return null;
	if (e.code === 'room_full') return { kind: 'full', room };
	if (e.status === 404 || e.status === 410) return { kind: 'dead' };
	return null;
}

/** "3 watching", "3 of 5 seats taken", "Nobody is watching yet" */
export function seatsLine(room: Pick<GuestLookup['room'], 'online' | 'capacity'>): string {
	if (room.capacity != null) return `${room.online} of ${room.capacity} seats taken`;
	return room.online > 0 ? `${room.online} watching now` : 'Nobody is watching yet';
}
