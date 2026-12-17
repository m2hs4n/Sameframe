import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Media, Playback, ServerMessage } from '../api/types';
import { CONFIRM_MS, RoomStore } from './room.svelte';

class FakeSocket {
	static last: FakeSocket | null = null;
	readyState = 0;
	sent: { t: string; id?: number; position?: number; [k: string]: unknown }[] = [];
	onopen: (() => void) | null = null;
	onmessage: ((ev: { data: string }) => void) | null = null;
	onclose: ((ev: { code: number; reason: string }) => void) | null = null;
	onerror: (() => void) | null = null;
	constructor() {
		FakeSocket.last = this;
	}
	send(s: string) {
		this.sent.push(JSON.parse(s) as FakeSocket['sent'][number]);
	}
	close() {
		this.readyState = 3;
	}
	open() {
		this.readyState = 1;
		this.onopen?.();
	}
	receive(msg: ServerMessage) {
		this.onmessage?.({ data: JSON.stringify(msg) });
	}
	/** Playback commands sent so far (pings and status reports left out). */
	get commands() {
		return this.sent.filter((m) => ['play', 'pause', 'seek', 'rate'].includes(m.t));
	}
}

const media: Media = {
	id: 'm1',
	source: 'file',
	kind: 'video',
	url: '/api/files/f1/stream',
	ref: 'f1',
	title: 'Film',
	thumbnail: null,
	duration: 600,
	addedBy: { id: 'u1', name: 'Sam', avatarColor: '#000000' },
	addedAt: 0,
	subtitles: []
};

const paused = (position: number, seq: number): Playback => ({
	media,
	playing: false,
	position,
	rate: 1,
	at: 1_000_000,
	seq
});

function join(
	notice: (m: string) => void = () => {},
	perms = { control: true, queue: true, chat: true, call: true }
) {
	const store = new RoomStore('r1', {
		url: 'ws://x/api/rooms/r1/ws',
		notice,
		WebSocketImpl: FakeSocket as unknown as typeof WebSocket
	});
	store.connect();
	const ws = FakeSocket.last!;
	ws.open();
	ws.receive({
		t: 'hello',
		self: {
			userId: 'u1',
			role: 'owner',
			isAdmin: false,
			perms
		},
		room: {
			id: 'r1',
			name: 'Room',
			ownerId: 'u1',
			settings: {} as never
		},
		members: [],
		playback: paused(100, 5),
		queue: [],
		chat: [],
		bans: [],
		call: { peers: [], max: 8 },
		now: 1_000_000
	});
	return { store, ws };
}

describe('RoomStore optimistic playback', () => {
	beforeEach(() => vi.useFakeTimers());
	afterEach(() => vi.useRealTimers());

	it('reverts a seek the server silently dropped', () => {
		const { store, ws } = join();
		store.seek(130);
		expect(ws.commands).toMatchObject([{ t: 'seek', position: 130 }]);
		expect(store.playback.position).toBe(130);
		vi.advanceTimersByTime(CONFIRM_MS - 1);
		expect(store.playback.position).toBe(130);
		vi.advanceTimersByTime(1);
		expect(store.playback.position).toBe(100);
		expect(store.playback.seq).toBe(5);
		store.destroy();
	});

	it('keeps a seek the server confirmed', () => {
		const { store, ws } = join();
		store.seek(130);
		ws.receive({ t: 'playback', playback: paused(130, 6), by: 'u1', cause: 'seek' });
		vi.advanceTimersByTime(CONFIRM_MS * 2);
		expect(store.playback.position).toBe(130);
		expect(store.playback.seq).toBe(6);
		store.destroy();
	});

	it('reverts a play the server dropped as a duplicate', () => {
		const { store } = join();
		store.play(100);
		expect(store.playback.playing).toBe(true);
		vi.advanceTimersByTime(CONFIRM_MS);
		expect(store.playback.playing).toBe(false);
		store.destroy();
	});

	it('reverts at once on an error echoing the command', () => {
		const { store, ws } = join();
		store.pause(140);
		const id = ws.commands[0].id!;
		ws.receive({ t: 'error', code: 'forbidden', message: 'No.', re: id });
		expect(store.playback.position).toBe(100);
		store.destroy();
	});

	it('neither sends nor applies a seek within 0.5 s of the current target', () => {
		const { store, ws } = join();
		store.seek(100.4);
		store.seek(99.6);
		expect(ws.commands).toEqual([]);
		expect(store.playback.position).toBe(100);
		store.seek(100.6);
		expect(ws.commands).toHaveLength(1);
		store.destroy();
	});
});

describe('RoomStore own quick commands (no command id in broadcasts)', () => {
	beforeEach(() => vi.useFakeTimers());
	afterEach(() => vi.useRealTimers());

	const own = (playback: Playback, cause: 'seek' | 'pause' | 'play' | 'rate') =>
		({ t: 'playback', playback, by: 'u1', cause }) as const;
	const playing = (position: number, seq: number): Playback => ({
		...paused(position, seq),
		playing: true
	});

	it('three quick seeks: older answers do not undo the newer optimistic state', () => {
		const { store, ws } = join();
		store.seekBy(10);
		store.seekBy(10);
		store.seekBy(10);
		expect(ws.commands.map((c) => c.position)).toEqual([110, 120, 130]);
		expect(store.playback.position).toBe(130);
		ws.receive(own(paused(110, 6), 'seek'));
		expect(store.playback.position).toBe(130);
		ws.receive(own(paused(120, 7), 'seek'));
		expect(store.playback.position).toBe(130);
		// The next press builds on what the viewer sees, not on a half-answered state.
		store.seekBy(10);
		expect(ws.commands.at(-1)).toMatchObject({ position: 140, seq: 7 });
		ws.receive(own(paused(130, 8), 'seek'));
		expect(store.playback.position).toBe(140);
		ws.receive(own(paused(140, 9), 'seek'));
		expect(store.playback).toMatchObject({ position: 140, seq: 9 });
		vi.advanceTimersByTime(CONFIRM_MS * 2);
		expect(store.playback).toMatchObject({ position: 140, seq: 9 });
		store.destroy();
	});

	it('a quick seek then pause stays paused while the seek is answered', () => {
		const { store, ws } = join();
		ws.receive({ t: 'playback', playback: playing(100, 6), by: 'u2', cause: 'play' });
		store.seek(130);
		store.pause(130.2);
		expect(store.playback).toMatchObject({ playing: false, position: 130.2 });
		ws.receive(own(playing(130, 7), 'seek'));
		expect(store.playback).toMatchObject({ playing: false, position: 130.2 });
		ws.receive(own(paused(130.2, 8), 'pause'));
		expect(store.playback).toMatchObject({ playing: false, position: 130.2, seq: 8 });
		store.destroy();
	});

	it('another member’s change wins over our unanswered seek', () => {
		const notices: string[] = [];
		const { store, ws } = join((m) => notices.push(m));
		store.seek(130);
		const id = ws.commands[0].id!;
		// The server applied Bea's pause first; our seek is now stale.
		ws.receive({ t: 'playback', playback: paused(102, 6), by: 'u2', cause: 'pause' });
		expect(store.playback).toMatchObject({ position: 102, seq: 6 });
		ws.receive({
			t: 'error',
			code: 'bad_request',
			message: 'Someone else changed playback.',
			re: id
		});
		expect(store.playback).toMatchObject({ position: 102, seq: 6 });
		expect(notices).toEqual(['Someone else changed playback.']);
		vi.advanceTimersByTime(CONFIRM_MS * 2);
		expect(store.playback.position).toBe(102);
		store.destroy();
	});

	it('our answered seek followed by another member’s pause ends at their state', () => {
		const { store, ws } = join();
		ws.receive({ t: 'playback', playback: playing(100, 6), by: 'u2', cause: 'play' });
		store.seek(130);
		ws.receive(own(playing(130, 7), 'seek'));
		expect(store.playback).toMatchObject({ playing: true, position: 130, seq: 7 });
		ws.receive({ t: 'playback', playback: paused(131, 8), by: 'u2', cause: 'pause' });
		expect(store.playback).toMatchObject({ playing: false, position: 131, seq: 8 });
		store.destroy();
	});

	it('a refused command in the middle still converges on the server state', () => {
		const { store, ws } = join(() => {});
		store.seekBy(10);
		store.seekBy(10);
		store.seekBy(10);
		const [, second] = ws.commands.map((c) => c.id!);
		ws.receive(own(paused(110, 6), 'seek'));
		ws.receive({ t: 'error', code: 'bad_request', message: 'No.', re: second });
		expect(store.playback.position).toBe(130);
		ws.receive(own(paused(130, 7), 'seek'));
		expect(store.playback).toMatchObject({ position: 130, seq: 7 });
		vi.advanceTimersByTime(CONFIRM_MS * 2);
		expect(store.playback).toMatchObject({ position: 130, seq: 7 });
		store.destroy();
	});

	it('the last refusal reverts to the server state; a lost answer reverts after CONFIRM_MS', () => {
		const { store, ws } = join(() => {});
		store.seekBy(10);
		store.seekBy(10);
		const [, second] = ws.commands.map((c) => c.id!);
		ws.receive(own(paused(110, 6), 'seek'));
		ws.receive({ t: 'error', code: 'bad_request', message: 'No.', re: second });
		expect(store.playback).toMatchObject({ position: 110, seq: 6 });

		store.seekBy(10);
		store.seekBy(10);
		ws.receive(own(paused(120, 7), 'seek'));
		expect(store.playback.position).toBe(130);
		// The server deduplicated the second one: nothing answers it.
		vi.advanceTimersByTime(CONFIRM_MS);
		expect(store.playback).toMatchObject({ position: 120, seq: 7 });
		store.destroy();
	});

	it('a subtitles update of the film keeps our unanswered seek', () => {
		const { store, ws } = join();
		store.seek(130);
		const track = {
			id: 's1',
			fileId: 'f1',
			label: 'English',
			language: 'en',
			origin: 'upload' as const,
			url: '/api/subtitles/s1.vtt?v=1',
			createdAt: 0
		};
		ws.receive({
			t: 'playback',
			playback: { ...paused(100, 6), media: { ...media, subtitles: [track] } },
			by: null,
			cause: 'media'
		});
		expect(store.playback.position).toBe(130);
		expect(store.playback.media?.subtitles).toEqual([track]);
		ws.receive(own(paused(130, 7), 'seek'));
		expect(store.playback).toMatchObject({ position: 130, seq: 7 });
		store.destroy();
	});
});

describe('RoomStore reactions, title reports and the call', () => {
	beforeEach(() => vi.useFakeTimers());
	afterEach(() => vi.useRealTimers());

	it('throttles reactions to the server limit and shows broadcasts for 2 s', () => {
		const { store, ws } = join();
		const sent = () => ws.sent.filter((m) => m.t === 'react');
		for (let i = 0; i < 7; i++) store.react('🎉');
		expect(sent()).toHaveLength(5);
		vi.advanceTimersByTime(3000);
		expect(store.react('👍')).toBe(true);
		expect(store.react('nope')).toBe(false);
		expect(sent()).toHaveLength(6);

		ws.receive({ t: 'reaction', userId: 'u2', emoji: '🔥' });
		expect(store.reactions).toMatchObject([{ userId: 'u2', emoji: '🔥' }]);
		vi.advanceTimersByTime(2500);
		expect(store.reactions).toEqual([]);
		store.destroy();
	});

	it('reports a YouTube title once, only for the placeholder, and hides a refusal', () => {
		const notices: string[] = [];
		const { store, ws } = join((m) => notices.push(m));
		const yt: Media = { ...media, id: 'y1', source: 'youtube', title: 'YouTube video' };
		ws.receive({
			t: 'playback',
			playback: { ...paused(0, 6), media: yt },
			by: null,
			cause: 'media'
		});
		store.reportTitle('y1', '  Big Buck Bunny  ');
		store.reportTitle('y1', 'Again');
		const metas = ws.sent.filter((m) => m.t === 'meta');
		expect(metas).toEqual([{ t: 'meta', mediaId: 'y1', title: 'Big Buck Bunny', id: metas[0].id }]);
		// An older server answers with an error: not shown.
		ws.receive({ t: 'error', code: 'bad_request', message: 'Invalid command', re: metas[0].id });
		expect(notices).toEqual([]);
		// A real title is never overwritten.
		const named: Media = { ...yt, id: 'y2', title: 'Sintel' };
		ws.receive({
			t: 'playback',
			playback: { ...paused(0, 7), media: named },
			by: null,
			cause: 'media'
		});
		store.reportTitle('y2', 'Other');
		expect(ws.sent.filter((m) => m.t === 'meta')).toHaveLength(1);
		store.destroy();
	});

	it('reports a YouTube title only with control or queue permission', () => {
		const yt: Media = { ...media, id: 'y1', source: 'youtube', title: 'YouTube video' };
		const meta = (perms: { control: boolean; queue: boolean }) => {
			const { store, ws } = join(() => {}, { ...perms, chat: true, call: true });
			ws.receive({
				t: 'playback',
				playback: { ...paused(0, 6), media: yt },
				by: null,
				cause: 'media'
			});
			store.reportTitle('y1', 'Big Buck Bunny');
			store.destroy();
			return ws.sent.filter((m) => m.t === 'meta').length;
		};
		expect(meta({ control: false, queue: false })).toBe(0);
		expect(meta({ control: false, queue: true })).toBe(1);
		expect(meta({ control: true, queue: false })).toBe(1);
	});

	it('forwards the call roster from hello and rtc messages', () => {
		const { store, ws } = join();
		ws.receive({
			t: 'rtc.peer',
			peer: {
				peerId: 'p1',
				user: { id: 'u2', name: 'Bea', avatarColor: '#000000' },
				audio: true,
				video: false
			}
		});
		expect(store.call.peers.map((p) => p.peerId)).toEqual(['p1']);
		ws.receive({ t: 'rtc.peer.gone', peerId: 'p1' });
		expect(store.call.peers).toEqual([]);
		store.destroy();
	});
});
