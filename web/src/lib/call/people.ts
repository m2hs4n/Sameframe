/**
 * The people strip's model (DESIGN §8.2): everyone in the room, callers first (you first,
 * then in the order they joined), then the people who only watch (you first, then the
 * People-tab order). Pure, so it is unit-tested without a browser.
 */
import type { Member, RtcPeer, UserRef } from '../api/types';
import { sortMembers } from '../room/perms';
import type { LinkState } from './peer';

export type PersonLink =
	/** Our connection to them is being set up. */
	| 'connecting'
	| 'connected'
	| 'failed'
	/** We are not in the call (or it is us): no media from them. */
	| null;

export type Person = {
	user: UserRef;
	self: boolean;
	/** In the room's call (for you: in it, or on the way in). */
	inCall: boolean;
	peerId: string | null;
	/** Microphone / camera on (as announced; yours as set locally). */
	audio: boolean;
	video: boolean;
	link: PersonLink;
	/** Their camera picture (yours: the local preview) when there is one to show. */
	stream: MediaStream | null;
	speaking: boolean;
	member: Member | null;
};

export type PeopleInput = {
	members: Member[];
	/** The server's call roster (join order). */
	peers: RtcPeer[];
	selfUserId: string | null;
	/** Our peerId while in the call. */
	selfPeerId: string | null;
	/** We are in the call or joining it. */
	selfActive: boolean;
	selfAudio: boolean;
	selfVideo: boolean;
	preview: MediaStream | null;
	links: Record<string, { state: LinkState; stream: MediaStream }>;
	/** User ids currently speaking. */
	speaking: ReadonlySet<string>;
};

export function buildPeople(i: PeopleInput): Person[] {
	const byUser = new Map(i.members.map((m) => [m.user.id, m]));
	const callers: Person[] = [];
	const seen = new Set<string>();

	// You first while you are in the call.
	const selfMember = i.selfUserId ? byUser.get(i.selfUserId) : undefined;
	const selfPeer = i.peers.find((p) => p.user.id === i.selfUserId);
	if (i.selfUserId && (i.selfActive || selfPeer)) {
		const user = selfMember?.user ?? selfPeer?.user;
		if (user) {
			callers.push({
				user,
				self: true,
				inCall: true,
				peerId: i.selfPeerId ?? selfPeer?.peerId ?? null,
				// This tab's own state; another tab's session shows what the server says.
				audio: i.selfActive ? i.selfAudio : !!selfPeer?.audio,
				video: i.selfActive ? i.selfVideo : !!selfPeer?.video,
				link: null,
				stream: i.selfActive && i.selfVideo ? i.preview : null,
				speaking: i.speaking.has(user.id),
				member: selfMember ?? null
			});
			seen.add(user.id);
		}
	}

	for (const p of i.peers) {
		if (seen.has(p.user.id)) continue;
		seen.add(p.user.id);
		const link = i.links[p.peerId];
		let state: PersonLink = null;
		if (i.selfActive && i.selfPeerId) state = link?.state ?? 'connecting';
		const member = byUser.get(p.user.id) ?? null;
		callers.push({
			user: member?.user ?? p.user,
			self: false,
			inCall: true,
			peerId: p.peerId,
			audio: p.audio,
			video: p.video,
			link: state,
			stream: link && p.video ? link.stream : null,
			speaking: p.audio && i.speaking.has(p.user.id),
			member
		});
	}

	const watchers: Person[] = [];
	const rest = sortMembers(i.members.filter((m) => !seen.has(m.user.id)));
	rest.sort((a, b) => Number(b.user.id === i.selfUserId) - Number(a.user.id === i.selfUserId));
	for (const m of rest) {
		watchers.push({
			user: m.user,
			self: m.user.id === i.selfUserId,
			inCall: false,
			peerId: null,
			audio: false,
			video: false,
			link: null,
			stream: null,
			speaking: false,
			member: m
		});
	}
	return [...callers, ...watchers];
}
