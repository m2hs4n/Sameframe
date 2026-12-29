import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Member, RoomInfo, RoomSettings } from '../api/types';

const getRoom = vi.fn<(id: string) => Promise<unknown>>();
vi.mock('../api', async (original) => {
	const real = await original<typeof import('../api')>();
	return { ...real, rooms: { ...real.rooms, getRoom: (id: string) => getRoom(id) } };
});
vi.mock('../api/rooms', async (original) => ({
	...(await original<typeof import('../api/rooms')>()),
	getRoom: (id: string) => getRoom(id)
}));

const { ApiError } = await import('../api/client');
const { entryBlock, entryErrorBlock, seatLabel, seatText } = await import('./entry');
const { goneActions } = await import('./gone');
const { canManageRoles, canModerate, canTransfer, effectivePerms, overrideFor } =
	await import('./perms');
const { RoomStore } = await import('./room.svelte');
const { plansWithLinks, publicLinkState } = await import('./share');

const settings: RoomSettings = {
	listed: false,
	locked: false,
	defaultControl: true,
	defaultQueue: true,
	defaultChat: true,
	defaultCall: true,
	autoplayNext: true,
	guestAccess: true
};

describe('room entry', () => {
	const lookup = (o: object = {}, room: object = {}) => ({
		banned: false,
		full: false,
		...o,
		room: { suspended: false, settings, ...room }
	});

	it('lets people in when nothing speaks against it', () => {
		expect(entryBlock(lookup())).toBeNull();
	});
	it('names the reason, the stronger one first', () => {
		expect(entryBlock(lookup({ full: true }))).toBe('full');
		expect(entryBlock(lookup({ full: true }, { suspended: true }))).toBe('suspended');
		expect(entryBlock(lookup({ banned: true, full: true }, { suspended: true }))).toBe('ban');
	});
	it('blames the lock only after a refusal, and not for people who were inside', () => {
		const locked = lookup({}, { settings: { ...settings, locked: true } });
		expect(entryBlock(locked)).toBeNull();
		expect(entryBlock(locked, { refused: true })).toBe('locked');
		expect(entryBlock(locked, { refused: true, everJoined: true })).toBeNull();
	});
	it('reads failed lookups', () => {
		expect(entryErrorBlock(new ApiError(404, 'not_found', ''))).toBe('not_found');
		expect(entryErrorBlock(new ApiError(402, 'plan_required', ''))).toBe('plan_required');
		expect(entryErrorBlock(new ApiError(403, 'room_full', ''))).toBe('full');
		expect(entryErrorBlock(new ApiError(403, 'forbidden', ''))).toBe('no_access');
		expect(entryErrorBlock(new ApiError(500, 'internal', ''))).toBeNull();
		expect(entryErrorBlock(new Error('offline'))).toBeNull();
	});
});

describe('seats', () => {
	it('shows the capacity only when there is one', () => {
		expect(seatText(3, 5)).toBe('3 / 5');
		expect(seatText(3, null)).toBe('3');
		expect(seatText(3, undefined)).toBe('3');
		expect(seatLabel(3, 5)).toBe('3 of 5 seats taken');
	});
});

describe('RoomStore.enter', () => {
	class FakeSocket {
		static count = 0;
		readyState = 0;
		constructor() {
			FakeSocket.count++;
		}
		send() {}
		close() {}
	}
	const open = () =>
		new RoomStore('r1', {
			url: 'ws://x/api/rooms/r1/ws',
			notice: () => {},
			WebSocketImpl: FakeSocket as unknown as typeof WebSocket
		});
	const info = { id: 'r1', capacity: 5, suspended: false, settings } as RoomInfo;
	beforeEach(() => {
		FakeSocket.count = 0;
		getRoom.mockReset();
	});

	it('connects when allowed and keeps the facts', async () => {
		getRoom.mockResolvedValue({ room: info, banned: false, full: false });
		const store = open();
		await store.enter();
		expect(FakeSocket.count).toBe(1);
		expect(store.capacity).toBe(5);
		store.destroy();
	});
	it('shows the full page without connecting', async () => {
		getRoom.mockResolvedValue({ room: info, banned: false, full: true });
		const store = open();
		await store.enter();
		expect(FakeSocket.count).toBe(0);
		expect([store.phase, store.gone]).toEqual(['gone', 'full']);
		store.destroy();
	});
	it('connects anyway when the lookup itself failed', async () => {
		getRoom.mockRejectedValue(new Error('offline'));
		const store = open();
		await store.enter();
		expect(FakeSocket.count).toBe(1);
		store.destroy();
	});
	it('does not connect after the page was left', async () => {
		getRoom.mockResolvedValue({ room: info, banned: false, full: false });
		const store = open();
		const entering = store.enter();
		store.destroy();
		await entering;
		expect(FakeSocket.count).toBe(0);
	});
});

describe('public link switch', () => {
	const plans = [
		{ name: 'Basic', publicLinks: false },
		{ name: 'Night', publicLinks: true },
		{ name: 'Club', publicLinks: true }
	];
	const base = {
		mode: 'production' as const,
		guestLinks: null,
		ownerLike: true,
		demo: false,
		isOwner: true,
		isAdmin: false,
		limits: { publicLinks: true },
		on: false,
		link: null,
		plans
	};

	it('is for owners and admins, never for the demo', () => {
		expect(publicLinkState({ ...base, ownerLike: false })).toEqual({ shown: false });
		expect(publicLinkState({ ...base, demo: true })).toEqual({ shown: false });
	});
	it('off and on with a plan that has it', () => {
		expect(publicLinkState(base)).toMatchObject({ on: false, disabled: false, reason: null });
		expect(publicLinkState({ ...base, on: true, link: '/g/x' })).toMatchObject({
			on: true,
			disabled: false,
			reason: null,
			link: '/g/x'
		});
	});
	it('locked with the plans that include it', () => {
		const s = publicLinkState({ ...base, limits: { publicLinks: false } });
		expect(s).toMatchObject({ disabled: true, seePlans: true });
		expect(s.shown && s.reason).toContain('Included in Night and Club.');
	});
	it('can always be switched off, even when the plan lost it', () => {
		expect(
			publicLinkState({ ...base, limits: { publicLinks: false }, on: true, link: null })
		).toMatchObject({ on: true, disabled: false, seePlans: true, link: null });
	});
	it('private mode hides it unless the admin allowed it', () => {
		const priv = { ...base, mode: 'private' as const, limits: null };
		expect(publicLinkState({ ...priv, guestLinks: false })).toEqual({ shown: false });
		expect(publicLinkState(priv)).toEqual({ shown: false });
		expect(publicLinkState({ ...priv, guestLinks: true })).toMatchObject({
			shown: true,
			disabled: false,
			seePlans: false
		});
	});
	it('lists plans in a sentence', () => {
		expect(plansWithLinks(plans.slice(0, 2))).toBe('Included in Night.');
		expect(plansWithLinks([])).toContain('No plan');
	});
});

describe('guests', () => {
	const owner = { userId: 'o', role: 'owner' as const, isAdmin: false };
	const member = (guest: boolean) =>
		({
			user: { id: 'g', name: 'Guest', avatarColor: '#000', guest },
			role: 'member',
			isAdmin: false,
			overrides: {}
		}) as unknown as Member;

	it('can be kicked and banned but not promoted or made owner', () => {
		expect(canModerate(owner, member(true))).toBe(true);
		expect(canManageRoles(owner, member(true))).toBe(false);
		expect(canTransfer(owner, member(true))).toBe(false);
		expect(canManageRoles(owner, member(false))).toBe(true);
	});
	it('start without control and queue; the owner can give them', () => {
		expect(effectivePerms(member(true), settings)).toEqual({
			control: false,
			queue: false,
			chat: true,
			call: true
		});
		expect(overrideFor(settings, 'control', true, true)).toBe(true);
		expect(overrideFor(settings, 'control', false, true)).toBeNull();
		expect(overrideFor(settings, 'control', true, false)).toBeNull();
	});
	it('are not sent to pages they don’t have', () => {
		const guest = { guest: true, owner: false, canSignUp: true };
		expect(goneActions('kick', guest)).toMatchObject({ rejoin: null, rooms: false, signUp: true });
		expect(goneActions('full', guest).rejoin).toBe('Try again');
		expect(goneActions('suspended', guest).plans).toBe(false);
	});
	it('the owner of a suspended room is sent to the plans, others are not', () => {
		const o = { guest: false, canSignUp: false };
		expect(goneActions('suspended', { ...o, owner: true }).plans).toBe(true);
		expect(goneActions('suspended', { ...o, owner: false }).plans).toBe(false);
	});
});
