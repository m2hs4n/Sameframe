/**
 * May this visitor enter the room, and if not, why (PRODUCTION §4.3, §5.2, §12.4)? Pure: the store
 * asks `GET /rooms/:id` before connecting and again after a refused upgrade (a browser reports
 * no HTTP status for a failed WebSocket), and shows what this decides.
 */
import { ApiError } from '../api/client';
import type { RoomLookup } from '../api/types';

export type EntryBlock =
	| 'ban'
	| 'locked'
	| 'full'
	/** the owner's plan ended */
	| 'suspended'
	/** the server wants a plan for another reason */
	| 'plan_required'
	| 'not_found'
	/** a guest of another room (PRODUCTION §3.3) */
	| 'no_access';

export type EntryOptions = {
	/** The socket was just refused: also blame the lock, which people who were here before pass. */
	refused?: boolean;
	/** The visitor was in the room during this visit. */
	everJoined?: boolean;
};

/** Why the visitor cannot enter, or null when nothing speaks against it. */
export function entryBlock(
	{
		room,
		banned,
		full
	}: Pick<RoomLookup, 'banned' | 'full'> & {
		room: Pick<RoomLookup['room'], 'suspended' | 'settings'>;
	},
	{ refused = false, everJoined = false }: EntryOptions = {}
): EntryBlock | null {
	if (banned) return 'ban';
	if (room.suspended) return 'suspended';
	if (refused && room.settings.locked && !everJoined) return 'locked';
	if (full) return 'full';
	return null;
}

/** The same for a failed `GET /rooms/:id`; null = not a verdict (network, 5xx, 401). */
export function entryErrorBlock(e: unknown): EntryBlock | null {
	if (!(e instanceof ApiError)) return null;
	if (e.status === 404) return 'not_found';
	if (e.status === 402) return 'plan_required';
	if (e.code === 'room_full') return 'full';
	if (e.status === 403) return 'no_access';
	return null;
}

/** "3 / 5" with a capacity, else "3" (PRODUCTION §12.4). */
export function seatText(people: number, capacity: number | null | undefined): string {
	return capacity == null ? String(people) : `${people} / ${capacity}`;
}

/** The same for a screen reader: "3 of 5 seats taken" / "3". */
export function seatLabel(people: number, capacity: number | null | undefined): string {
	return capacity == null ? String(people) : `${people} of ${capacity} seats taken`;
}
