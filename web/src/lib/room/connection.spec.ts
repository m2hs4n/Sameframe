import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { backoffDelay, mayReconnect, RoomConnection, type CloseInfo } from './connection';

class FakeSocket {
	static all: FakeSocket[] = [];
	readyState = 0;
	sent: string[] = [];
	onopen: (() => void) | null = null;
	onmessage: ((ev: { data: string }) => void) | null = null;
	onclose: ((ev: { code: number; reason: string }) => void) | null = null;
	onerror: (() => void) | null = null;
	constructor(public url: string) {
		FakeSocket.all.push(this);
	}
	send(s: string) {
		this.sent.push(s);
	}
	close() {
		this.readyState = 3;
	}
	open() {
		this.readyState = 1;
		this.onopen?.();
	}
	receive(msg: object) {
		this.onmessage?.({ data: JSON.stringify(msg) });
	}
	drop(code: number) {
		this.readyState = 3;
		this.onclose?.({ code, reason: '' });
	}
}

const last = () => FakeSocket.all[FakeSocket.all.length - 1];

function make() {
	const states: string[] = [];
	const closes: CloseInfo[] = [];
	const messages: unknown[] = [];
	const conn = new RoomConnection(
		'ws://x/api/rooms/r/ws',
		{
			message: (m) => messages.push(m),
			state: (s) => states.push(s),
			close: (i) => closes.push(i)
		},
		{ WebSocketImpl: FakeSocket as unknown as typeof WebSocket }
	);
	return { conn, states, closes, messages };
}

describe('backoff', () => {
	it('grows 0.5 → 8 s (±20 % jitter) and caps', () => {
		vi.spyOn(Math, 'random').mockReturnValue(0.5); // no jitter
		expect([1, 2, 3, 4, 5, 6, 10].map((a) => backoffDelay(a))).toEqual([
			500, 1000, 2000, 4000, 8000, 8000, 8000
		]);
		vi.restoreAllMocks();
		for (let a = 1; a < 12; a++) {
			const d = backoffDelay(a);
			expect(d).toBeGreaterThanOrEqual(500);
			expect(d).toBeLessThanOrEqual(8000);
		}
	});
});

describe('close-code policy', () => {
	it('never reconnects after 4001 / 4002 or a kicked message', () => {
		expect(mayReconnect(4001, null)).toBe(false);
		expect(mayReconnect(4002, null)).toBe(false);
		expect(mayReconnect(1000, 'kick')).toBe(false);
		expect(mayReconnect(4001, 'too_many_connections')).toBe(false);
	});
	it('always reconnects after 1001, 1006, 1008, 1011', () => {
		for (const c of [1001, 1006, 1008, 1011]) expect(mayReconnect(c, null)).toBe(true);
	});
});

describe('RoomConnection', () => {
	beforeEach(() => {
		FakeSocket.all = [];
		vi.useFakeTimers();
		vi.spyOn(Math, 'random').mockReturnValue(0.5);
	});
	afterEach(() => {
		vi.useRealTimers();
		vi.restoreAllMocks();
	});

	it('numbers commands and leaves pings without id', () => {
		const { conn } = make();
		conn.connect();
		last().open();
		expect(conn.send({ t: 'ping', c: 1 })).toBeNull();
		expect(conn.send({ t: 'chat', text: 'hi' })).toBe(1);
		expect(conn.send({ t: 'queue.next' })).toBe(2);
		expect(last().sent.map((s) => JSON.parse(s) as unknown)).toEqual([
			{ t: 'ping', c: 1 },
			{ t: 'chat', text: 'hi', id: 1 },
			{ t: 'queue.next', id: 2 }
		]);
		conn.close();
	});

	it('does not send while disconnected', () => {
		const { conn } = make();
		conn.connect();
		expect(conn.send({ t: 'chat', text: 'x' })).toBeNull();
		conn.close();
	});

	it('reconnects with backoff after an abnormal close and resets after hello', () => {
		const { conn, states, closes } = make();
		conn.connect();
		last().open();
		last().receive({ t: 'hello' });
		last().drop(1006);
		expect(states.at(-1)).toBe('reconnecting');
		expect(closes[0]).toMatchObject({
			code: 1006,
			willReconnect: true,
			attempts: 1,
			beforeHello: false
		});
		vi.advanceTimersByTime(499);
		expect(FakeSocket.all).toHaveLength(1);
		vi.advanceTimersByTime(1);
		expect(FakeSocket.all).toHaveLength(2);
		// Fails before hello twice → 1 s then 2 s.
		last().drop(1006);
		expect(closes[1]).toMatchObject({ attempts: 2, beforeHello: true });
		vi.advanceTimersByTime(1000);
		expect(FakeSocket.all).toHaveLength(3);
		last().drop(1006);
		vi.advanceTimersByTime(1999);
		expect(FakeSocket.all).toHaveLength(3);
		vi.advanceTimersByTime(1);
		expect(FakeSocket.all).toHaveLength(4);
		last().open();
		last().receive({ t: 'hello' });
		last().drop(1001);
		expect(closes.at(-1)).toMatchObject({ attempts: 1 });
		conn.close();
	});

	it('stops for good after kicked / 4001', () => {
		const { conn, states, closes, messages } = make();
		conn.connect();
		last().open();
		last().receive({ t: 'kicked', reason: 'ban' });
		last().drop(4001);
		expect(messages).toEqual([{ t: 'kicked', reason: 'ban' }]);
		expect(closes[0]).toMatchObject({ kicked: 'ban', willReconnect: false });
		expect(states.at(-1)).toBe('closed');
		vi.advanceTimersByTime(60_000);
		expect(FakeSocket.all).toHaveLength(1);
	});

	it('stops after 4002 (session ended)', () => {
		const { conn, closes } = make();
		conn.connect();
		last().open();
		last().drop(4002);
		expect(closes[0].willReconnect).toBe(false);
		vi.advanceTimersByTime(60_000);
		expect(FakeSocket.all).toHaveLength(1);
		expect(conn.state).toBe('closed');
	});

	it('drops a socket that leaves a ping unanswered and reconnects', () => {
		const { conn, closes } = make();
		conn.connect();
		last().open();
		conn.send({ t: 'ping', c: 1 });
		vi.advanceTimersByTime(29_000);
		expect(closes).toEqual([]);
		vi.advanceTimersByTime(7_000);
		expect(closes[0]).toMatchObject({ reason: 'silent', willReconnect: true });
		conn.close();
	});

	it('is not fooled by quiet periods without pings', () => {
		const { conn, closes } = make();
		conn.connect();
		last().open();
		vi.advanceTimersByTime(120_000);
		expect(closes).toEqual([]);
		// A ping answered by any message clears the suspicion.
		conn.send({ t: 'ping', c: 1 });
		vi.advanceTimersByTime(20_000);
		last().receive({ t: 'pong', c: 1, s: 2 });
		vi.advanceTimersByTime(60_000);
		expect(closes).toEqual([]);
		conn.close();
	});

	describe('in a hidden tab', () => {
		let doc: EventTarget & { hidden: boolean; visibilityState: string };
		beforeEach(() => {
			doc = Object.assign(new EventTarget(), { hidden: true, visibilityState: 'hidden' });
			vi.stubGlobal('window', new EventTarget());
			vi.stubGlobal('document', doc);
		});
		afterEach(() => vi.unstubAllGlobals());

		const show = () => {
			doc.hidden = false;
			doc.visibilityState = 'visible';
			doc.dispatchEvent(new Event('visibilitychange'));
		};

		it('never declares silence while hidden', () => {
			const { conn, closes } = make();
			conn.connect();
			last().open();
			// Throttled timers: one ping, then nothing for minutes.
			conn.send({ t: 'ping', c: 1 });
			vi.advanceTimersByTime(300_000);
			expect(closes).toEqual([]);
			conn.close();
		});

		it('probes with a fresh ping when visible again and keeps a healthy socket', () => {
			const { conn, closes } = make();
			conn.connect();
			last().open();
			conn.send({ t: 'ping', c: 1 });
			vi.advanceTimersByTime(300_000);
			show();
			const sent = last().sent.map((x) => JSON.parse(x) as { t: string });
			expect(sent.map((m) => m.t)).toEqual(['ping', 'ping']);
			expect(closes).toEqual([]);
			vi.advanceTimersByTime(10_000);
			last().receive({ t: 'pong', c: 1, s: 2 });
			vi.advanceTimersByTime(60_000);
			expect(closes).toEqual([]);
			conn.close();
		});

		it('drops the socket when the probe stays unanswered', () => {
			const { conn, closes } = make();
			conn.connect();
			last().open();
			conn.send({ t: 'ping', c: 1 });
			vi.advanceTimersByTime(300_000);
			show();
			vi.advanceTimersByTime(25_000);
			expect(closes).toEqual([]);
			vi.advanceTimersByTime(11_000);
			expect(closes[0]).toMatchObject({ reason: 'silent', willReconnect: true });
			conn.close();
		});
	});
});
