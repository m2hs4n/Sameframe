/**
 * Realistic API fixtures (PROTOCOL.md types) for the screenshot script.
 * Not shipped in the app bundle.
 */
import type { AdminStats, Invite, RoomInfo, User, UserRef } from '../src/lib/api/types.ts';

const NOW = Date.now();
const MIN = 60_000;
const HOUR = 60 * MIN;
const DAY = 24 * HOUR;

export const admin: User = {
	id: 'u_admin',
	username: 'mohsen',
	displayName: 'Mohsen',
	avatarColor: '#ffb224',
	role: 'admin',
	canCreateRooms: true,
	canUpload: true,
	canDownload: true,
	canManageLibrary: true,
	disabled: false,
	createdAt: NOW - 90 * DAY,
	lastSeenAt: NOW - 2 * MIN,
	email: 'mohsen@example.com',
	guest: false
};

export const viewer: User = {
	id: 'u_ava',
	username: 'ava.stone',
	displayName: 'Ava Stone',
	avatarColor: '#3e63dd',
	role: 'user',
	canCreateRooms: false,
	canUpload: false,
	canDownload: false,
	canManageLibrary: false,
	disabled: false,
	createdAt: NOW - 20 * DAY,
	lastSeenAt: NOW - 3 * HOUR,
	email: 'ava@example.com',
	guest: false
};

export const users: User[] = [
	admin,
	viewer,
	{
		...viewer,
		id: 'u_sam',
		username: 'sam',
		displayName: 'Sam Rivera',
		avatarColor: '#46a758',
		canCreateRooms: true,
		canUpload: true,
		lastSeenAt: NOW - 25 * MIN
	},
	{
		...viewer,
		id: 'u_kai',
		username: 'kai_n',
		displayName: 'Kai Nakamura-Whitfield the Third',
		avatarColor: '#d6409f',
		canCreateRooms: true,
		canUpload: true,
		canDownload: true,
		lastSeenAt: NOW - 4 * DAY
	},
	{
		...viewer,
		id: 'u_old',
		username: 'oldfriend',
		displayName: 'Old Friend',
		avatarColor: '#8b8d98',
		disabled: true,
		lastSeenAt: null
	}
];

const ref = (u: User): UserRef => ({ id: u.id, name: u.displayName, avatarColor: u.avatarColor });

const settings = {
	listed: false,
	locked: false,
	defaultControl: true,
	defaultQueue: true,
	defaultChat: true,
	defaultCall: true,
	autoplayNext: true,
	guestAccess: false
};

/** The production-edition fields of a room (PRODUCTION §10.1), private-mode values. */
const productionRoom = {
	capacity: null,
	demo: false,
	suspended: false,
	calls: true,
	guestLink: null
};

export function roomsFor(me: User): { mine: RoomInfo[]; listed: RoomInfo[]; recent: RoomInfo[] } {
	const mine: RoomInfo[] = [
		{
			id: 'mv8Kq2xA1z',
			name: 'Movie night',
			ownerId: me.id,
			owner: ref(me),
			settings: { ...settings, listed: true },
			createdAt: NOW - 10 * DAY,
			lastActiveAt: NOW - 1 * MIN,
			...productionRoom,
			online: 3,
			nowPlaying: {
				title: 'Big Buck Bunny — 4K 60fps official release',
				thumbnail: '/thumbs/bunny.svg',
				kind: 'video'
			}
		},
		{
			id: 'lofi00beats',
			name: 'Late night lo-fi with a very long room name that keeps going',
			ownerId: me.id,
			owner: ref(me),
			settings: { ...settings, locked: true },
			createdAt: NOW - 30 * DAY,
			lastActiveAt: NOW - 5 * HOUR,
			...productionRoom,
			online: 0,
			nowPlaying: { title: 'Rainy café — 2 hour mix', thumbnail: null, kind: 'audio' }
		}
	];
	const recent: RoomInfo[] = [
		{
			id: 'anime4ever',
			name: 'Anime club',
			ownerId: 'u_kai',
			owner: { id: 'u_kai', name: 'Kai Nakamura-Whitfield the Third', avatarColor: '#d6409f' },
			settings,
			createdAt: NOW - 50 * DAY,
			lastActiveAt: NOW - 2 * DAY,
			...productionRoom,
			online: 0,
			nowPlaying: null
		}
	];
	const listed: RoomInfo[] = [
		{
			id: 'f1watchpty',
			name: 'F1 replays',
			ownerId: 'u_sam',
			owner: { id: 'u_sam', name: 'Sam Rivera', avatarColor: '#46a758' },
			settings: { ...settings, listed: true },
			createdAt: NOW - 3 * DAY,
			lastActiveAt: NOW - 10 * MIN,
			...productionRoom,
			online: 12,
			nowPlaying: { title: 'Monaco GP highlights', thumbnail: '/thumbs/f1.svg', kind: 'video' }
		}
	];
	return me.role === 'admin' || me.canCreateRooms
		? { mine, listed, recent }
		: { mine: [], listed, recent };
}

export const invites: Invite[] = [
	{
		code: 'Zq3pN8vLx2kT',
		maxUses: 5,
		uses: 2,
		expiresAt: NOW + 5 * DAY,
		createdAt: NOW - 2 * DAY,
		canCreateRooms: true,
		canUpload: true,
		canDownload: false,
		canManageLibrary: false
	},
	{
		code: 'Hh7Yt1cRm0Qa',
		maxUses: 1,
		uses: 0,
		expiresAt: NOW + 20 * HOUR,
		createdAt: NOW - 4 * HOUR,
		canCreateRooms: true,
		canUpload: false,
		canDownload: false,
		canManageLibrary: false
	},
	{
		code: 'Old0ne9Xp4Ww',
		maxUses: 1,
		uses: 1,
		expiresAt: NOW - 1 * DAY,
		createdAt: NOW - 8 * DAY,
		canCreateRooms: false,
		canUpload: false,
		canDownload: false,
		canManageLibrary: false
	}
];

export const stats: AdminStats = {
	users: 5,
	rooms: 4,
	files: 128,
	libraryBytes: 412.6 * 1024 ** 3,
	diskFreeBytes: 1.2 * 1024 ** 4,
	diskTotalBytes: 1.8 * 1024 ** 4,
	version: '0.1.0',
	ffmpegVersion: '7.1.1',
	ytdlpVersion: '2026.11.30'
};
