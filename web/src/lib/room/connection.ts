/**
 * Room WebSocket client (PROTOCOL §3).
 *
 * - Typed messages; every command except `ping` gets an increasing `id` (echoed in `error.re`).
 * - Auto-reconnect with exponential backoff 0.5 s → 8 s (ARCHITECTURE §11.10). Never after
 *   close codes 4001 / 4002 or after a `kicked` message; always after anything else.
 * - A watchdog closes connections that went silent (half-open sockets after a network switch):
 *   only when a `ping` was sent more than `silenceMs` ago and nothing arrived since. It is
 *   skipped while the tab is hidden (timers there may fire only once a minute); coming back to
 *   the foreground sends a fresh ping and gives it the normal timeout. Coming back online
 *   retries a lost connection immediately.
 * - The caller resynchronises completely from every `hello`.
 */
import { WS_CLOSE, type ClientMessage, type KickReason, type ServerMessage } from '../api/types';
import { localNow } from './clock';

export type ConnectionState =
	/** First connection attempt in progress. */
	| 'connecting'
	/** Socket open (hello may still be in flight). */
	| 'open'
	/** Lost; waiting for the next attempt. */
	| 'reconnecting'
	/** Closed for good (kicked, session ended, or closed by us). */
	| 'closed';

export type CloseInfo = {
	code: number;
	reason: string;
	/** Set when the server sent `kicked` before closing. */
	kicked: KickReason | null;
	/** Whether a reconnect is scheduled. */
	willReconnect: boolean;
	/** Consecutive failed attempts since the last successful hello. */
	attempts: number;
	/** The socket never delivered `hello` (upgrade refused, server down, …). */
	beforeHello: boolean;
};

type ClientCommand = ClientMessage extends infer M
	? M extends unknown
		? Omit<M, 'id'>
		: never
	: never;

export type ConnectionHandlers = {
	message: (msg: ServerMessage) => void;
	state: (state: ConnectionState) => void;
	/** After each close; `info.willReconnect` tells whether another attempt follows. */
	close?: (info: CloseInfo) => void;
	/** The socket opened (before hello). */
	open?: () => void;
};

export type ConnectionOptions = {
	minBackoffMs?: number;
	maxBackoffMs?: number;
	/** Close a socket that answered nothing for this long (ms) after a ping. */
	silenceMs?: number;
	WebSocketImpl?: typeof WebSocket;
};

export const MIN_BACKOFF_MS = 500;
export const MAX_BACKOFF_MS = 8000;
export const SILENCE_MS = 30_000;

/** Exponential backoff with ±20 % jitter: 0.5, 1, 2, 4, 8, 8, … s. */
export function backoffDelay(attempt: number, min = MIN_BACKOFF_MS, max = MAX_BACKOFF_MS) {
	const base = Math.min(max, min * 2 ** Math.max(0, attempt - 1));
	const jitter = base * 0.2 * (Math.random() * 2 - 1);
	return Math.round(Math.min(max, Math.max(min, base + jitter)));
}

/** Whether a close code allows reconnecting (PROTOCOL §4: never after 4001 / 4002). */
export function mayReconnect(code: number, kicked: KickReason | null): boolean {
	if (kicked) return false;
	return code !== WS_CLOSE.KICKED && code !== WS_CLOSE.SESSION_ENDED;
}

export class RoomConnection {
	state: ConnectionState = 'connecting';
	#url: string;
	#h: ConnectionHandlers;
	#ws: WebSocket | null = null;
	#nextId = 1;
	#attempts = 0;
	#retry: ReturnType<typeof setTimeout> | null = null;
	#watchdog: ReturnType<typeof setInterval> | null = null;
	/** Epoch ms of the first ping sent since the last message arrived (null: none pending). */
	#pingSentAt: number | null = null;
	#gotHello = false;
	#kicked: KickReason | null = null;
	#stopped = false;
	#opts: Required<Omit<ConnectionOptions, 'WebSocketImpl'>> & { WebSocketImpl: typeof WebSocket };

	constructor(url: string, handlers: ConnectionHandlers, opts: ConnectionOptions = {}) {
		this.#url = url;
		this.#h = handlers;
		this.#opts = {
			minBackoffMs: opts.minBackoffMs ?? MIN_BACKOFF_MS,
			maxBackoffMs: opts.maxBackoffMs ?? MAX_BACKOFF_MS,
			silenceMs: opts.silenceMs ?? SILENCE_MS,
			WebSocketImpl: opts.WebSocketImpl ?? WebSocket
		};
	}

	get connected() {
		return this.state === 'open' && this.#ws?.readyState === 1;
	}

	connect() {
		this.#stopped = false;
		this.#open();
		if (typeof window !== 'undefined') {
			window.addEventListener('online', this.#wake);
			document.addEventListener('visibilitychange', this.#onVisible);
		}
		this.#watchdog ??= setInterval(this.#checkSilence, 5000);
	}

	/**
	 * Sends a command. Returns its `id` (null for ping, or when the socket isn't open —
	 * commands are not queued: state is resynchronised from `hello` after reconnecting).
	 */
	send(cmd: ClientCommand): number | null {
		const ws = this.#ws;
		if (!ws || ws.readyState !== 1) return null;
		if (cmd.t === 'ping') {
			ws.send(JSON.stringify(cmd));
			this.#pingSentAt ??= Date.now();
			return null;
		}
		const id = this.#nextId++;
		ws.send(JSON.stringify({ ...cmd, id }));
		return id;
	}

	/** Closes for good (leaving the room). */
	close() {
		this.#stopped = true;
		this.#clearTimers();
		if (typeof window !== 'undefined') {
			window.removeEventListener('online', this.#wake);
			document.removeEventListener('visibilitychange', this.#onVisible);
		}
		const ws = this.#ws;
		this.#ws = null;
		if (ws) {
			ws.onopen = ws.onmessage = ws.onclose = ws.onerror = null;
			try {
				ws.close(1000, 'leaving');
			} catch {
				/* already closed */
			}
		}
		this.#setState('closed');
	}

	/** Retry now instead of waiting for the backoff (e.g. a "Reconnect" button). */
	retryNow = () => {
		if (this.#stopped || this.state !== 'reconnecting') return;
		if (this.#retry) clearTimeout(this.#retry);
		this.#retry = null;
		this.#open();
	};

	#open() {
		if (this.#stopped) return;
		this.#gotHello = false;
		this.#kicked = null;
		let ws: WebSocket;
		try {
			ws = new this.#opts.WebSocketImpl(this.#url);
		} catch {
			this.#handleClose(1006, 'could not open');
			return;
		}
		this.#ws = ws;
		this.#pingSentAt = null;
		ws.onopen = () => {
			this.#setState('open');
			this.#h.open?.();
		};
		ws.onmessage = (ev: MessageEvent) => {
			this.#pingSentAt = null;
			let msg: ServerMessage;
			try {
				msg = JSON.parse(String(ev.data)) as ServerMessage;
			} catch {
				return;
			}
			if (msg.t === 'hello') {
				this.#gotHello = true;
				this.#attempts = 0;
			} else if (msg.t === 'kicked') {
				this.#kicked = msg.reason;
			}
			this.#h.message(msg);
		};
		ws.onclose = (ev: CloseEvent) => {
			if (this.#ws !== ws) return;
			this.#ws = null;
			this.#handleClose(ev.code, ev.reason);
		};
		ws.onerror = () => {
			/* onclose follows */
		};
	}

	#handleClose(code: number, reason: string) {
		if (this.#stopped) return;
		const kicked = this.#kicked;
		const willReconnect = mayReconnect(code, kicked);
		const beforeHello = !this.#gotHello;
		this.#attempts++;
		if (!willReconnect) {
			this.#stopped = true;
			this.#clearTimers();
			this.#setState('closed');
		} else {
			this.#setState('reconnecting');
			const delay = backoffDelay(this.#attempts, this.#opts.minBackoffMs, this.#opts.maxBackoffMs);
			this.#retry = setTimeout(() => {
				this.#retry = null;
				this.#open();
			}, delay);
		}
		this.#h.close?.({
			code,
			reason,
			kicked,
			willReconnect,
			attempts: this.#attempts,
			beforeHello
		});
	}

	#setState(s: ConnectionState) {
		if (this.state === s) return;
		this.state = s;
		this.#h.state(s);
	}

	#checkSilence = () => {
		const ws = this.#ws;
		if (!ws || ws.readyState !== 1 || isHidden()) return;
		const sent = this.#pingSentAt;
		if (sent !== null && Date.now() - sent > this.#opts.silenceMs) {
			// Half-open socket: drop it and reconnect.
			ws.onopen = ws.onmessage = ws.onclose = ws.onerror = null;
			this.#ws = null;
			try {
				ws.close();
			} catch {
				/* ignore */
			}
			this.#handleClose(1006, 'silent');
		}
	};

	#wake = () => this.retryNow();

	#onVisible = () => {
		if (document.visibilityState !== 'visible') return;
		if (this.connected) {
			// Whatever was pending while hidden proves nothing: probe now, normal timeout.
			this.#pingSentAt = null;
			this.send({ t: 'ping', c: localNow() });
		}
		this.retryNow();
	};

	#clearTimers() {
		if (this.#retry) clearTimeout(this.#retry);
		this.#retry = null;
		if (this.#watchdog) clearInterval(this.#watchdog);
		this.#watchdog = null;
	}
}

const isHidden = () => typeof document !== 'undefined' && document.hidden;
