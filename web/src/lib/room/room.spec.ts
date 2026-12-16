import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Media, Playback, ServerMessage } from '../api/types';
import { CONFIRM_MS, RoomStore } from './room.svelte';

class FakeSocket {
	static last: FakeSocket | null = null;
	readyState = 0;
	sent: { t: string; id?: number; position?: number }[] = [];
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
	addedAt: 0
};

const paused = (position: number, seq: number): Playback => ({
	media,
	playing: false,
	position,
	rate: 1,
	at: 1_000_000,
	seq
});

function join() {
	const store = new RoomStore('r1', {
		url: 'ws://x/api/rooms/r1/ws',
		notice: () => {},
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
			perms: { control: true, queue: true, chat: true }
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
