import { API_BASE } from './client';
import type { SseEventMap, SseEventName } from './types';

/**
 * Shared Server-Sent Events connection to `GET /api/events` (PROTOCOL §2.9).
 *
 * One EventSource for the whole app, opened on the first subscription and closed when the
 * last subscriber leaves. Reconnects by itself with backoff (0.5 s → 8 s). Because events
 * sent while disconnected are lost, subscribe to `open` and refetch your list when
 * `reconnected` is true.
 *
 * ```ts
 * const off = events.on('file', (file) => { ... });
 * const off2 = events.onOpen(({ reconnected }) => reconnected && reload());
 * onDestroy(() => { off(); off2(); });
 * ```
 */

type Listener<K extends SseEventName> = (data: SseEventMap[K]) => void;
type OpenListener = (info: { reconnected: boolean }) => void;
export type SseState = 'idle' | 'connecting' | 'open' | 'reconnecting';

const MIN_BACKOFF = 500;
const MAX_BACKOFF = 8000;
const EVENT_NAMES: SseEventName[] = [
	'download',
	'download.removed',
	'file',
	'file.removed',
	'folder'
];

class EventStream {
	#source: EventSource | null = null;
	#listeners = new Map<SseEventName, Set<Listener<SseEventName>>>();
	#openListeners = new Set<OpenListener>();
	#stateListeners = new Set<(s: SseState) => void>();
	#backoff = MIN_BACKOFF;
	#timer: ReturnType<typeof setTimeout> | null = null;
	#everOpened = false;
	#state: SseState = 'idle';

	get state(): SseState {
		return this.#state;
	}

	/** Subscribe to one event type. Returns an unsubscribe function. */
	on<K extends SseEventName>(name: K, fn: Listener<K>): () => void {
		let set = this.#listeners.get(name);
		if (!set) this.#listeners.set(name, (set = new Set()));
		set.add(fn as Listener<SseEventName>);
		this.#ensure();
		return () => {
			set.delete(fn as Listener<SseEventName>);
			this.#maybeClose();
		};
	}

	/** Called whenever the stream (re)opens. `reconnected` is true after a drop. */
	onOpen(fn: OpenListener): () => void {
		this.#openListeners.add(fn);
		this.#ensure();
		return () => {
			this.#openListeners.delete(fn);
			this.#maybeClose();
		};
	}

	/** Observe connection state (e.g. to show a "reconnecting" hint). */
	onState(fn: (s: SseState) => void): () => void {
		this.#stateListeners.add(fn);
		fn(this.#state);
		return () => this.#stateListeners.delete(fn);
	}

	/** Close the connection now (e.g. on sign out). It reopens on the next subscription. */
	close() {
		this.#teardown();
		this.#everOpened = false;
		this.#setState('idle');
	}

	#subscriberCount() {
		let n = this.#openListeners.size;
		for (const s of this.#listeners.values()) n += s.size;
		return n;
	}

	#setState(s: SseState) {
		this.#state = s;
		for (const fn of this.#stateListeners) fn(s);
	}

	#ensure() {
		if (typeof EventSource === 'undefined') return;
		if (this.#source || this.#timer) return;
		this.#connect();
	}

	#maybeClose() {
		if (this.#subscriberCount() === 0) this.close();
	}

	#connect() {
		this.#timer = null;
		this.#setState(this.#everOpened ? 'reconnecting' : 'connecting');
		const es = new EventSource(`${API_BASE}/events`, { withCredentials: true });
		this.#source = es;

		es.onopen = () => {
			const reconnected = this.#everOpened;
			this.#everOpened = true;
			this.#backoff = MIN_BACKOFF;
			this.#setState('open');
			for (const fn of this.#openListeners) fn({ reconnected });
		};

		es.onerror = () => {
			// Take over reconnection ourselves so a non-200 response (which would leave the
			// EventSource CLOSED forever) is retried too, with our own backoff.
			this.#teardown();
			if (this.#subscriberCount() === 0) return this.#setState('idle');
			this.#setState('reconnecting');
			const delay = this.#backoff * (0.8 + Math.random() * 0.4);
			this.#backoff = Math.min(this.#backoff * 2, MAX_BACKOFF);
			this.#timer = setTimeout(() => this.#connect(), delay);
		};

		for (const name of EVENT_NAMES) {
			es.addEventListener(name, (ev) => {
				const set = this.#listeners.get(name);
				if (!set?.size) return;
				let data: SseEventMap[typeof name];
				try {
					data = JSON.parse((ev as MessageEvent<string>).data) as SseEventMap[typeof name];
				} catch {
					return;
				}
				for (const fn of set) fn(data);
			});
		}
	}

	#teardown() {
		if (this.#timer) clearTimeout(this.#timer);
		this.#timer = null;
		if (this.#source) {
			this.#source.onopen = null;
			this.#source.onerror = null;
			this.#source.close();
			this.#source = null;
		}
	}
}

export const events = new EventStream();
