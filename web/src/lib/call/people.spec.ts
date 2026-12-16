import { describe, expect, it } from 'vitest';
import type { Member, RtcPeer } from '../api/types';
import { buildPeople, type PeopleInput } from './people';

const member = (id: string, role: Member['role'] = 'member'): Member => ({
	user: { id, name: id, avatarColor: '#336699' },
	role,
	isAdmin: false,
	perms: { control: true, queue: true, chat: true, call: true },
	overrides: { control: null, queue: null, chat: null, call: null },
	status: 'ready',
	connections: 1
});
const peer = (peerId: string, id: string, audio = true, video = false): RtcPeer => ({
	peerId,
	user: { id, name: id, avatarColor: '#336699' },
	audio,
	video
});

const base = (over: Partial<PeopleInput> = {}): PeopleInput => ({
	members: [member('ann'), member('bob'), member('me'), member('zoe', 'owner')],
	peers: [],
	selfUserId: 'me',
	selfPeerId: null,
	selfActive: false,
	selfAudio: false,
	selfVideo: false,
	preview: null,
	links: {},
	speaking: new Set(),
	...over
});

describe('people strip order', () => {
	it('nobody in the call: you first, then the People-tab order, all watching', () => {
		const p = buildPeople(base());
		expect(p.map((x) => x.user.id)).toEqual(['me', 'zoe', 'ann', 'bob']);
		expect(p.every((x) => !x.inCall)).toBe(true);
	});

	it('callers first (you first, then join order), then the others', () => {
		const p = buildPeople(
			base({
				peers: [peer('p2', 'bob', true, true), peer('p1', 'me'), peer('p3', 'ann', false)],
				selfPeerId: 'p1',
				selfActive: true,
				selfAudio: true,
				links: {},
				speaking: new Set(['bob', 'ann'])
			})
		);
		expect(p.map((x) => [x.user.id, x.inCall])).toEqual([
			['me', true],
			['bob', true],
			['ann', true],
			['zoe', false]
		]);
		expect(p[1].link).toBe('connecting');
		// Muted people never show the speaking ring.
		expect(p[1].speaking).toBe(true);
		expect(p[2].speaking).toBe(false);
	});

	it('without joining you see who is in the call but no media', () => {
		const p = buildPeople(base({ peers: [peer('p2', 'bob', true, true)] }));
		expect(p[0]).toMatchObject({ user: { id: 'bob' }, inCall: true, link: null, stream: null });
	});
});
