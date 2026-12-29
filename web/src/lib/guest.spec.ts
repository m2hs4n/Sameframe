import { describe, expect, it } from 'vitest';
import { ApiError } from './api/client';
import type { GuestLookup, User } from './api/types';
import { decideGuestEntry, guestJoinFailure, seatsLine } from './guest';

const lookup = (over: Partial<GuestLookup> = {}): GuestLookup => ({
	room: {
		id: 'r1',
		name: 'Movie night',
		owner: { id: 'u1', name: 'Ava', avatarColor: '#3e63dd' },
		online: 2,
		capacity: 5
	},
	full: false,
	...over
});

const user = (over: Partial<User> = {}): User => ({
	id: 'u2',
	username: 'sam',
	displayName: 'Sam',
	avatarColor: '#46a758',
	role: 'user',
	canCreateRooms: false,
	canUpload: false,
	canDownload: false,
	canManageLibrary: false,
	disabled: false,
	createdAt: 0,
	lastSeenAt: null,
	email: null,
	guest: false,
	...over
});

describe('decideGuestEntry', () => {
	it('signed out: the name form', () => {
		expect(decideGuestEntry({ user: null, lookup: lookup(), lookupError: null })).toMatchObject({
			kind: 'form'
		});
	});
	it('an account goes straight to the room, even when it is full', () => {
		expect(
			decideGuestEntry({ user: user(), lookup: lookup({ full: true }), lookupError: null })
		).toEqual({ kind: 'enter', roomId: 'r1' });
	});
	it('a guest of this room goes back in; a guest of another room gets the form', () => {
		const g = user({ guest: true });
		expect(
			decideGuestEntry({ user: g, lookup: lookup(), lookupError: null, guestOfThisRoom: true })
		).toEqual({ kind: 'enter', roomId: 'r1' });
		expect(
			decideGuestEntry({ user: g, lookup: lookup(), lookupError: null, guestOfThisRoom: false })
				.kind
		).toBe('form');
	});
	it('a full room says so', () => {
		expect(
			decideGuestEntry({ user: null, lookup: lookup({ full: true }), lookupError: null }).kind
		).toBe('full');
	});
	it('a dead link (404) and an unreachable server are different', () => {
		expect(
			decideGuestEntry({
				user: null,
				lookup: null,
				lookupError: new ApiError(404, 'not_found', 'Gone')
			})
		).toEqual({ kind: 'dead' });
		expect(
			decideGuestEntry({
				user: null,
				lookup: null,
				lookupError: new ApiError(0, 'network', 'Offline')
			})
		).toEqual({ kind: 'error', message: 'Offline' });
	});
});

describe('guest join failures', () => {
	const room = lookup().room;
	it('maps room_full and a dead link to their states', () => {
		expect(guestJoinFailure(new ApiError(403, 'room_full', 'Full'), room)).toEqual({
			kind: 'full',
			room
		});
		expect(guestJoinFailure(new ApiError(404, 'not_found', 'Gone'), room)).toEqual({
			kind: 'dead'
		});
		expect(guestJoinFailure(new ApiError(429, 'rate_limited', 'Slow down'), room)).toBeNull();
	});
	it('words the seats', () => {
		expect(seatsLine({ online: 3, capacity: 5 })).toBe('3 of 5 seats taken');
		expect(seatsLine({ online: 3, capacity: null })).toBe('3 watching now');
		expect(seatsLine({ online: 0, capacity: null })).toBe('Nobody is watching yet');
	});
});
