/**
 * "Watch in room…" (DESIGN §5.4): open the room's WebSocket just long enough to queue a
 * library file, then let the caller navigate into the room.
 *
 * Mode `now` when the room is idle per the `hello` (no media, or the last item finished
 * and the queue is empty — PROTOCOL §4), otherwise `last`.
 */
import { rooms } from '../../api';
import type { HelloMessage, QueueAddMode, ServerMessage } from '../../api/types';

const HELLO_TIMEOUT = 8000;
/** How long to wait for the server's broadcast confirming the add. */
const CONFIRM_TIMEOUT = 4000;

export class WatchError extends Error {}

/** Whether nothing is playing (PROTOCOL §4 "idle"). */
export function isIdle(hello: Pick<HelloMessage, 'playback' | 'queue' | 'now'>): boolean {
	const p = hello.playback;
	if (!p.media) return true;
	if (p.playing || hello.queue.length > 0) return false;
	const d = p.media.duration;
	return d != null && p.position >= d - 1;
}

export type QueueResult = { mode: QueueAddMode };

export function queueInRoom(
	roomId: string,
	fileId: string,
	socketUrl: string = rooms.roomSocketUrl(roomId)
): Promise<QueueResult> {
	return new Promise((resolve, reject) => {
		let ws: WebSocket;
		try {
			ws = new WebSocket(socketUrl);
		} catch {
			return reject(new WebSocketFailure());
		}
		let settled = false;
		let mode: QueueAddMode | null = null;
		let timer = setTimeout(() => fail(new WebSocketFailure()), HELLO_TIMEOUT);

		const finish = (fn: () => void) => {
			if (settled) return;
			settled = true;
			clearTimeout(timer);
			ws.onmessage = ws.onclose = ws.onerror = null;
			try {
				ws.close(1000);
			} catch {
				/* already closed */
			}
			fn();
		};
		const fail = (e: Error) => finish(() => reject(e));
		const done = () => finish(() => resolve({ mode: mode ?? 'last' }));

		ws.onerror = () => fail(new WebSocketFailure());
		ws.onclose = (ev) => {
			if (ev.code === 4001 || ev.code === 4002) {
				fail(new WatchError('You can’t join this room.'));
			} else {
				fail(new WebSocketFailure());
			}
		};
		ws.onmessage = (ev) => {
			let msg: ServerMessage;
			try {
				msg = JSON.parse(String(ev.data)) as ServerMessage;
			} catch {
				return;
			}
			if (msg.t === 'hello') {
				if (!msg.self.perms.queue) {
					return fail(new WatchError('You can’t add to the queue in this room.'));
				}
				mode = isIdle(msg) ? 'now' : 'last';
				ws.send(JSON.stringify({ t: 'queue.add', fileId, mode, id: 1 }));
				clearTimeout(timer);
				// No individual ack: a queue/playback broadcast means it worked; silence is
				// treated as success too (the room page shows the truth).
				timer = setTimeout(done, CONFIRM_TIMEOUT);
			} else if (msg.t === 'error' && (msg.re === 1 || mode !== null)) {
				fail(new WatchError(msg.message));
			} else if ((msg.t === 'queue' || msg.t === 'playback') && mode !== null) {
				done();
			} else if (msg.t === 'kicked') {
				fail(new WatchError('You can’t join this room.'));
			}
		};
	});
}

class WebSocketFailure extends WatchError {
	constructor() {
		super('Couldn’t connect to that room. It may be locked, or you may be banned.');
	}
}
