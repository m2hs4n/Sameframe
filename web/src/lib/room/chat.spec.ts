import { describe, expect, it } from 'vitest';
import type { ChatMessage } from '../api/types';
import { asUrl, groupChat, isMediaUrl, linkify } from './chat';
import {
	canModerate,
	canManageRoles,
	canTransfer,
	effectivePerms,
	overrideFor,
	permDefault,
	sortMembers
} from './perms';

const ava = { id: 'a', name: 'Ava', avatarColor: '#ff0000' };
const sam = { id: 's', name: 'Sam', avatarColor: '#00ff00' };
const msg = (id: string, user: typeof ava | null, at: number, text = 'x'): ChatMessage => ({
	id,
	kind: user ? 'user' : 'system',
	user,
	text,
	at
});

describe('groupChat', () => {
	it('groups consecutive messages by the same author within 3 minutes', () => {
		const g = groupChat([
			msg('1', ava, 0),
			msg('2', ava, 60_000),
			msg('3', ava, 60_000 + 180_000),
			msg('4', ava, 60_000 + 180_001 + 180_000),
			msg('5', sam, 600_000),
			msg('6', null, 600_001),
			msg('7', sam, 600_002)
		]);
		expect(g.map((x) => (x.kind === 'user' ? x.messages.map((m) => m.id).join('') : 'S'))).toEqual([
			'123',
			'4',
			'5',
			'S',
			'7'
		]);
	});
});

describe('linkify', () => {
	it('splits text and links', () => {
		expect(linkify('see https://youtu.be/abc and http://x.io/a.mp4.')).toEqual([
			{ type: 'text', text: 'see ' },
			{ type: 'link', href: 'https://youtu.be/abc', text: 'https://youtu.be/abc' },
			{ type: 'text', text: ' and ' },
			{ type: 'link', href: 'http://x.io/a.mp4', text: 'http://x.io/a.mp4' },
			{ type: 'text', text: '.' }
		]);
	});
	it('keeps balanced parentheses', () => {
		expect(linkify('(https://en.wikipedia.org/wiki/Film_(genre))')[1]).toEqual({
			type: 'link',
			href: 'https://en.wikipedia.org/wiki/Film_(genre)',
			text: 'https://en.wikipedia.org/wiki/Film_(genre)'
		});
	});
	it('never links other schemes', () => {
		expect(linkify('javascript:alert(1) <b>hi</b>')).toEqual([
			{ type: 'text', text: 'javascript:alert(1) <b>hi</b>' }
		]);
	});
});

describe('isMediaUrl / asUrl', () => {
	it('recognises YouTube and media files', () => {
		expect(isMediaUrl('https://www.youtube.com/watch?v=abc')).toBe(true);
		expect(isMediaUrl('https://youtu.be/abc')).toBe(true);
		expect(isMediaUrl('https://cdn.x/stream/master.m3u8')).toBe(true);
		expect(isMediaUrl('https://cdn.x/a.MP3')).toBe(true);
		expect(isMediaUrl('https://example.com/page')).toBe(false);
		expect(isMediaUrl('ftp://x/a.mp4')).toBe(false);
	});
	it('accepts a single http(s) URL only', () => {
		expect(asUrl('  https://x.io/a.mp4 ')).toBe('https://x.io/a.mp4');
		expect(asUrl('hello https://x.io')).toBeNull();
		expect(asUrl('x.io/a.mp4')).toBeNull();
	});
});

describe('room permissions', () => {
	const settings = {
		listed: false,
		locked: false,
		defaultControl: true,
		defaultQueue: false,
		defaultChat: true,
		defaultCall: false,
		autoplayNext: true,
		guestAccess: false
	};
	const none = { control: null, queue: null, chat: null, call: null };
	it('privileged roles hold everything; members follow override ?? default', () => {
		expect(
			effectivePerms({ role: 'moderator', isAdmin: false, overrides: none }, settings)
		).toEqual({
			control: true,
			queue: true,
			chat: true,
			call: true
		});
		expect(
			effectivePerms(
				{ role: 'member', isAdmin: false, overrides: { ...none, control: false, queue: true } },
				settings
			)
		).toEqual({ control: false, queue: true, chat: true, call: false });
		expect(
			effectivePerms(
				{ role: 'member', isAdmin: false, overrides: { ...none, call: true } },
				settings
			).call
		).toBe(true);
	});

	it('call follows the same override rules as the other permissions', () => {
		expect(permDefault(settings, 'call')).toBe(false);
		expect(permDefault(settings, 'chat')).toBe(true);
		// Allowing what the default denies needs an explicit override…
		expect(overrideFor(settings, 'call', true)).toBe(true);
		// …and going back to the default clears it.
		expect(overrideFor(settings, 'call', false)).toBeNull();
		expect(overrideFor(settings, 'chat', false)).toBe(false);
		expect(overrideFor({ ...settings, defaultCall: true }, 'call', true)).toBeNull();
	});

	const member = (id: string, role: 'owner' | 'moderator' | 'member', isAdmin = false) => ({
		user: { id, name: id, avatarColor: '#000000' },
		role,
		isAdmin
	});
	const owner = { userId: 'o', role: 'owner' as const, isAdmin: false };
	const mod = { userId: 'm', role: 'moderator' as const, isAdmin: false };
	const admin = { userId: 'x', role: 'member' as const, isAdmin: true };

	it('moderation rules', () => {
		expect(canModerate(owner, member('u', 'member'))).toBe(true);
		expect(canModerate(owner, member('m2', 'moderator'))).toBe(true);
		expect(canModerate(owner, member('o', 'owner'))).toBe(false);
		expect(canModerate(owner, member('x', 'member', true))).toBe(false);
		expect(canModerate(mod, member('u', 'member'))).toBe(true);
		expect(canModerate(mod, member('m2', 'moderator'))).toBe(false);
		expect(canModerate(mod, member('m', 'moderator'))).toBe(false);
		expect(canModerate(admin, member('x2', 'member', true))).toBe(true);
		expect(canModerate(admin, member('o', 'owner'))).toBe(false);
		expect(
			canModerate({ userId: 'u', role: 'member', isAdmin: false }, member('v', 'member'))
		).toBe(false);
	});

	it('role management is owner-only', () => {
		expect(canManageRoles(owner, member('u', 'member'))).toBe(true);
		expect(canManageRoles(mod, member('u', 'member'))).toBe(false);
		expect(canManageRoles(admin, member('u', 'member'))).toBe(true);
		expect(canManageRoles(owner, member('o', 'owner'))).toBe(false);
	});

	it('only an admin changes the role of an admin; ownership can go to anyone', () => {
		const adminMember = member('x2', 'member', true);
		const adminMod = member('x3', 'moderator', true);
		expect(canManageRoles(owner, adminMember)).toBe(false);
		expect(canManageRoles(owner, adminMod)).toBe(false);
		expect(canManageRoles(admin, adminMember)).toBe(true);
		expect(canManageRoles(admin, adminMod)).toBe(true);
		expect(canTransfer(owner, adminMember)).toBe(true);
		expect(canTransfer(owner, member('u', 'member'))).toBe(true);
		expect(canTransfer(mod, member('u', 'member'))).toBe(false);
		expect(canTransfer(owner, member('o', 'owner'))).toBe(false);
	});

	it('sorts owner → moderators → members, then by name', () => {
		const list = [
			{ ...member('z', 'member'), user: { id: 'z', name: 'zed', avatarColor: '' } },
			{ ...member('b', 'moderator'), user: { id: 'b', name: 'Bea', avatarColor: '' } },
			{ ...member('a', 'member'), user: { id: 'a', name: 'Ann', avatarColor: '' } },
			{ ...member('o', 'owner'), user: { id: 'o', name: 'Otto', avatarColor: '' } }
		].map((m) => ({
			...m,
			perms: { control: true, queue: true, chat: true, call: true },
			overrides: none,
			status: 'idle' as const,
			connections: 1
		}));
		expect(sortMembers(list).map((m) => m.user.name)).toEqual(['Otto', 'Bea', 'Ann', 'zed']);
	});
});
