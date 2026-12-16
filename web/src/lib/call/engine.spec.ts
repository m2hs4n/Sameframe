import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { RtcPeer, ServerMessage } from '../api/types';
import {
	CallEngine,
	CONTROL_LIMIT,
	ICE_TEXT,
	JOIN_LIMIT,
	RATE_TEXT,
	type CallCommand
} from './engine';
import { FakeMediaDevices, FakeMediaStream, FakePeer, FakeTrack, flush } from './fakes';
import { BITRATE_LARGE, BITRATE_SMALL, callSupport, mediaErrorKind } from './media';
import { CONNECT_TIMEOUT_MS, isPolite, PeerLink } from './peer';
import { CallPrefs } from './prefs';

const peer = (peerId: string, userId: string, audio = true, video = false): RtcPeer => ({
	peerId,
	user: { id: userId, name: userId.toUpperCase(), avatarColor: '#336699' },
	audio,
	video
});

const hello = (peers: RtcPeer[] = []): ServerMessage =>
	({
		t: 'hello',
		self: { userId: 'me', role: 'member', isAdmin: false, perms: {} },
		room: {},
		members: [],
		playback: {},
		queue: [],
		chat: [],
		bans: [],
		call: { peers, max: 8 },
		now: 0
	}) as unknown as ServerMessage;

function setup(
	opts: { supported?: boolean; now?: () => number; Peer?: typeof RTCPeerConnection } = {}
) {
	const sent: (CallCommand & { id: number })[] = [];
	let nextId = 1;
	let connected = true;
	const notices: string[] = [];
	const media = new FakeMediaDevices();
	const engine = new CallEngine({
		send: (c) => {
			if (!connected) return null;
			const id = nextId++;
			sent.push({ ...c, id });
			return id;
		},
		notice: (m) => notices.push(m),
		prefs: new CallPrefs(null),
		Peer: opts.Peer ?? (FakePeer as unknown as typeof RTCPeerConnection),
		MediaStreamImpl: FakeMediaStream as unknown as typeof MediaStream,
		mediaDevices: media as unknown as MediaDevices,
		supported: () => opts.supported ?? true,
		restartDelayMs: 50,
		now: opts.now
	});
	const of = <T extends CallCommand['t']>(t: T) =>
		sent.filter((c): c is Extract<CallCommand, { t: T }> & { id: number } => c.t === t);
	const signals = (to?: string) => of('rtc.signal').filter((s) => to === undefined || s.to === to);
	const offers = (to?: string) => signals(to).filter((s) => s.data.description?.type === 'offer');
	const pcOf = (peerId: string) => engine.links.get(peerId)!.pc as unknown as FakePeer;
	const tx = (peerId: string, kind: 'audio' | 'video') =>
		pcOf(peerId).transceivers.find((t) => t.receiver.track.kind === kind)!;
	return {
		engine,
		sent,
		notices,
		media,
		of,
		signals,
		offers,
		pcOf,
		tx,
		setConnected: (v: boolean) => (connected = v)
	};
}

/** Joins and receives `rtc.joined` with `others` already in the call. */
async function joined(
	s: ReturnType<typeof setup>,
	others: RtcPeer[],
	want = { audio: true, video: false },
	self = 'p5'
) {
	s.engine.handle(hello(others));
	await s.engine.join(want);
	s.engine.handle({ t: 'rtc.joined', self, peers: others, iceServers: [{ urls: 'stun:x' }] });
	s.engine.handle({ t: 'rtc.peer', peer: peer(self, 'me', want.audio, want.video) });
	await flush();
}

const answer = (s: ReturnType<typeof setup>, from: string) => {
	s.engine.handle({
		t: 'rtc.signal',
		from,
		data: { description: { type: 'answer', sdp: `answer-from-${from}` } }
	});
	return flush();
};

beforeEach(() => {
	FakePeer.all = [];
});

describe('joining', () => {
	it('captures only what is switched on (mic only → no camera prompt)', async () => {
		const s = setup();
		await s.engine.join({ audio: true, video: false });
		expect(s.media.calls).toHaveLength(1);
		expect(s.media.calls[0].audio).toMatchObject({
			echoCancellation: true,
			noiseSuppression: true,
			autoGainControl: true
		});
		expect(s.media.calls[0].video).toBeUndefined();
		expect(s.of('rtc.join')).toMatchObject([{ audio: true, video: false }]);
		expect(s.engine.phase).toBe('joining');
	});

	it('asks for the camera at 640×360, 24 fps, front-facing', async () => {
		const s = setup();
		await s.engine.join({ audio: false, video: true });
		expect(s.media.calls[0].audio).toBeUndefined();
		expect(s.media.calls[0].video).toMatchObject({
			width: { ideal: 640 },
			height: { ideal: 360 },
			frameRate: { ideal: 24 },
			facingMode: 'user'
		});
	});

	it('joins with both off without touching any device', async () => {
		const s = setup();
		await s.engine.join({ audio: false, video: false });
		expect(s.media.calls).toHaveLength(0);
		expect(s.of('rtc.join')).toMatchObject([{ audio: false, video: false }]);
	});

	it('sends one offer to every participant already in the call (fan-out)', async () => {
		const s = setup();
		await joined(s, [peer('p1', 'u1'), peer('p2', 'u2', true, true)]);
		expect(s.engine.phase).toBe('in');
		expect([...s.engine.links.keys()]).toEqual(['p1', 'p2']);
		expect(s.offers('p1')).toHaveLength(1);
		expect(s.offers('p2')).toHaveLength(1);
		for (const id of ['p1', 'p2']) {
			const pc = s.pcOf(id);
			expect(pc.config.iceServers).toEqual([{ urls: 'stun:x' }]);
			expect(pc.transceivers.map((t) => [t.receiver.track.kind, t.direction])).toEqual([
				['audio', 'sendrecv'],
				['video', 'sendrecv']
			]);
			expect(s.tx(id, 'audio').sender.track).toBe(s.engine.mic);
			expect(s.tx(id, 'video').sender.track).toBeNull();
		}
		// ICE candidates trickle to the right peer.
		expect(s.signals('p1').some((x) => x.data.candidate)).toBe(true);
	});

	it('existing participants only answer the newcomer’s offer', async () => {
		const s = setup();
		await joined(s, []);
		s.engine.handle({ t: 'rtc.peer', peer: peer('p9', 'u9') });
		await flush();
		expect(s.engine.links.size).toBe(0);
		s.engine.handle({
			t: 'rtc.signal',
			from: 'p9',
			data: { description: { type: 'offer', sdp: 'offer-from-p9' } }
		});
		await flush();
		const link = s.engine.links.get('p9')!;
		expect(link).toBeDefined();
		expect(s.offers()).toHaveLength(0);
		expect(s.signals('p9').find((x) => x.data.description)?.data.description?.type).toBe('answer');
		expect(s.pcOf('p9').transceivers.every((t) => t.direction === 'sendrecv')).toBe(true);
		expect(s.tx('p9', 'audio').sender.track).toBe(s.engine.mic);
		expect(link.stream.getTracks()).toHaveLength(2);
		// The candidate that follows is applied.
		s.engine.handle({
			t: 'rtc.signal',
			from: 'p9',
			data: { candidate: { candidate: 'c1', sdpMid: '0' } }
		});
		await flush();
		expect(s.pcOf('p9').candidates).toEqual([{ candidate: 'c1', sdpMid: '0' }]);
	});

	it('accepts signals only from participants in the server’s roster', async () => {
		const s = setup();
		await joined(s, [peer('p1', 'u1')]);
		const before = FakePeer.all.length;
		const offer = { description: { type: 'offer' as const, sdp: 'x' } };
		s.engine.handle({ t: 'rtc.signal', from: 'stranger', data: offer });
		s.engine.handle({ t: 'rtc.signal', from: 'p5', data: offer }); // ourselves
		await flush();
		expect(FakePeer.all.length).toBe(before);
		expect(s.engine.links.has('stranger')).toBe(false);
		// Not in the call: nothing is accepted at all.
		const idle = setup();
		idle.engine.handle(hello([peer('p1', 'u1')]));
		idle.engine.handle({ t: 'rtc.signal', from: 'p1', data: offer });
		await flush();
		expect(idle.engine.links.size).toBe(0);
	});

	it('a full page load never joins by itself', () => {
		const s = setup();
		s.engine.handle(hello([peer('p1', 'u1')]));
		expect(s.of('rtc.join')).toHaveLength(0);
		expect(s.engine.phase).toBe('idle');
		expect(s.engine.roster.size).toBe(1);
	});
});

describe('perfect negotiation', () => {
	it('the greater peerId is polite (plain string comparison)', () => {
		expect(isPolite('b', 'a')).toBe(true);
		expect(isPolite('a', 'b')).toBe(false);
		expect(isPolite('Zz', 'a')).toBe(false); // 'Z' < 'a' in code units
	});

	it('resolves glare: the polite side rolls back, the impolite side ignores', async () => {
		const wire: { from: PeerLink; data: object }[] = [];
		const mk = (self: string, other: string, initiator: boolean) =>
			new PeerLink({
				peerId: other,
				selfId: self,
				iceServers: [],
				initiator,
				send: (data) => wire.push({ from: links[self], data }),
				tracks: () => ({ audio: null, video: null }),
				videoBitrate: () => BITRATE_SMALL,
				onChange: () => {},
				Peer: FakePeer as unknown as typeof RTCPeerConnection,
				MediaStreamImpl: FakeMediaStream as unknown as typeof MediaStream
			});
		const links: Record<string, PeerLink> = {};
		links.a = mk('a', 'b', true); // impolite
		links.b = mk('b', 'a', false); // polite
		const deliver = async () => {
			while (wire.length) {
				const { from, data } = wire.shift()!;
				const to = from === links.a ? links.b : links.a;
				await to.signal(data);
				await flush();
			}
		};
		await flush();
		await deliver();
		const pa = links.a.pc as unknown as FakePeer;
		const pb = links.b.pc as unknown as FakePeer;
		expect(pa.signalingState).toBe('stable');
		expect(pb.signalingState).toBe('stable');
		// Both restart ICE at the same moment → both offer → glare.
		pa.restartIce();
		pb.restartIce();
		await flush();
		expect(pa.signalingState).toBe('have-local-offer');
		expect(pb.signalingState).toBe('have-local-offer');
		await deliver();
		expect(pb.rollbacks).toBe(1);
		expect(pa.rollbacks).toBe(0);
		expect(pa.signalingState).toBe('stable');
		expect(pb.signalingState).toBe('stable');
		links.a.close();
		links.b.close();
	});
});

describe('toggles', () => {
	it('camera / mic = replaceTrack + rtc.state, never a new offer', async () => {
		const s = setup();
		await joined(s, [peer('p1', 'u1')]);
		await answer(s, 'p1');
		const offersBefore = s.offers().length;
		const pc = s.pcOf('p1');

		await s.engine.setCamera(true);
		await flush();
		const cam = s.engine.cam as unknown as FakeTrack;
		expect(cam.kind).toBe('video');
		expect(s.tx('p1', 'video').sender.track).toBe(cam);
		expect(s.of('rtc.state').at(-1)).toMatchObject({ audio: true, video: true });

		await s.engine.setCamera(false);
		await flush();
		expect(cam.readyState).toBe('ended'); // the camera light goes off
		expect(s.tx('p1', 'video').sender.track).toBeNull();
		expect(s.engine.preview).toBeNull();
		expect(s.of('rtc.state').at(-1)).toMatchObject({ audio: true, video: false });

		const mic = s.engine.mic as unknown as FakeTrack;
		await s.engine.setMic(false);
		await flush();
		expect(mic.enabled).toBe(false);
		expect(mic.readyState).toBe('live'); // kept: unmuting is instant
		expect(s.of('rtc.state').at(-1)).toMatchObject({ audio: false, video: false });
		await s.engine.setMic(true);
		expect(mic.enabled).toBe(true);

		expect(s.offers()).toHaveLength(offersBefore);
		expect(pc.signalingState).toBe('stable');
	});

	it('turning the mic on after joining without it captures it then', async () => {
		const s = setup();
		await joined(s, [peer('p1', 'u1')], { audio: false, video: false });
		expect(s.media.calls).toHaveLength(0);
		await s.engine.setMic(true);
		await flush();
		expect(s.media.calls).toHaveLength(1);
		expect(s.tx('p1', 'audio').sender.track).toBe(s.engine.mic);
		expect(s.of('rtc.state').at(-1)).toMatchObject({ audio: true });
	});
});

describe('bitrate', () => {
	it('600 kbit/s with ≤ 4 peers, 250 kbit/s above, re-applied across the boundary', async () => {
		const s = setup();
		const four = ['p1', 'p2', 'p3', 'p4'].map((p, i) => peer(p, `u${i}`));
		await joined(s, four, { audio: true, video: true });
		for (const p of four) await answer(s, p.peerId);
		const rates = () =>
			[...s.engine.links.keys()].map(
				(id) => s.tx(id, 'video').sender.params.encodings[0]?.maxBitrate
			);
		expect(rates()).toEqual([BITRATE_SMALL, BITRATE_SMALL, BITRATE_SMALL, BITRATE_SMALL]);

		// A fifth person joins and offers.
		s.engine.handle({ t: 'rtc.peer', peer: peer('p6', 'u6') });
		s.engine.handle({
			t: 'rtc.signal',
			from: 'p6',
			data: { description: { type: 'offer', sdp: 'o6' } }
		});
		await flush();
		expect(rates()).toEqual(Array(5).fill(BITRATE_LARGE));

		s.engine.handle({ t: 'rtc.peer.gone', peerId: 'p6' });
		await flush();
		expect(rates()).toEqual(Array(4).fill(BITRATE_SMALL));
	});
});

describe('teardown', () => {
	it('rtc.peer.gone closes that connection only', async () => {
		const s = setup();
		await joined(s, [peer('p1', 'u1'), peer('p2', 'u2')]);
		const p1 = s.pcOf('p1');
		s.engine.handle({ t: 'rtc.peer.gone', peerId: 'p1' });
		expect(p1.closed).toBe(true);
		expect([...s.engine.links.keys()]).toEqual(['p2']);
		expect(s.engine.roster.has('p1')).toBe(false);
		expect(s.engine.phase).toBe('in');
	});

	it('rtc.left closes everything, stops every local track and explains why', async () => {
		const s = setup();
		await joined(s, [peer('p1', 'u1'), peer('p2', 'u2')], { audio: true, video: true });
		const pcs = [s.pcOf('p1'), s.pcOf('p2')];
		const tracks = [s.engine.mic, s.engine.cam] as unknown as FakeTrack[];
		s.engine.handle({ t: 'rtc.left', reason: 'forbidden' });
		expect(pcs.every((p) => p.closed)).toBe(true);
		expect(tracks.every((t) => t.readyState === 'ended')).toBe(true);
		expect(s.engine.phase).toBe('idle');
		expect(s.engine.error).toBe('forbidden');
		expect(s.notices.at(-1)).toMatch(/no longer allowed/);

		const m = setup();
		await joined(m, [peer('p1', 'u1')]);
		m.engine.handle({ t: 'rtc.left', reason: 'moved' });
		expect(m.engine.error).toBeNull();
		expect(m.notices.at(-1)).toMatch(/another tab/);
	});

	it('leave() and destroy() send rtc.leave and stop the tracks', async () => {
		const s = setup();
		await joined(s, [peer('p1', 'u1')], { audio: true, video: true });
		const pc = s.pcOf('p1');
		const tracks = [s.engine.mic, s.engine.cam] as unknown as FakeTrack[];
		s.engine.destroy();
		expect(s.of('rtc.leave')).toHaveLength(1);
		expect(pc.closed).toBe(true);
		expect(tracks.every((t) => t.stops === 1)).toBe(true);
		expect(s.engine.links.size).toBe(0);
		expect(s.engine.mic).toBeNull();
	});

	it('leaving while the prompt is open releases the device once it is granted', async () => {
		const s = setup();
		const p = s.engine.join({ audio: true, video: false });
		expect(s.engine.phase).toBe('asking');
		s.engine.leave();
		await p;
		expect(s.media.tracks.every((t) => t.readyState === 'ended')).toBe(true);
		expect(s.of('rtc.join')).toHaveLength(0);
	});
});

describe('reconnects', () => {
	it('re-joins with the same mic / camera after the socket comes back', async () => {
		const s = setup();
		await joined(s, [peer('p1', 'u1')], { audio: true, video: true });
		await s.engine.setMic(false);
		const pc = s.pcOf('p1');
		const mic = s.engine.mic as unknown as FakeTrack;

		s.setConnected(false);
		s.engine.connectionChanged('reconnecting');
		expect(s.engine.phase).toBe('reconnecting');
		expect(pc.closed).toBe(true);
		expect(mic.readyState).toBe('live'); // devices stay on during the blip

		s.setConnected(true);
		s.engine.connectionChanged('open');
		s.engine.handle(hello([peer('p1', 'u1')]));
		expect(s.of('rtc.join').at(-1)).toMatchObject({ audio: false, video: true });
		expect(s.engine.phase).toBe('joining');
		s.engine.handle({
			t: 'rtc.joined',
			self: 'p7',
			peers: [peer('p1', 'u1')],
			iceServers: []
		});
		await flush();
		expect(s.engine.selfId).toBe('p7');
		expect(s.engine.links.get('p1')!.pc).not.toBe(pc);
		expect(s.offers('p1')).toHaveLength(2);
		expect(s.tx('p1', 'audio').sender.track).toBe(mic);
	});

	it('an ICE failure restarts ICE once, then marks the person failed; retry restarts again', async () => {
		vi.useFakeTimers();
		try {
			const s = setup();
			await joined(s, [peer('p1', 'u1')]);
			await answer(s, 'p1');
			const pc = s.pcOf('p1');
			pc.setIce('connected');
			expect(s.engine.linkState('p1')).toBe('connected');
			pc.setIce('failed');
			expect(s.engine.linkState('p1')).toBe('connecting');
			await vi.advanceTimersByTimeAsync(60);
			expect(pc.restarts).toBe(1);
			expect(s.offers('p1')).toHaveLength(2);
			pc.setIce('failed');
			expect(s.engine.linkState('p1')).toBe('failed');
			s.engine.retry('p1');
			expect(s.engine.linkState('p1')).toBe('connecting');
			// The restart offer was never answered: it is rolled back so a new one can be made.
			await flush();
			expect(pc.rollbacks).toBe(1);
			expect(pc.restarts).toBe(2);
			expect(s.offers('p1')).toHaveLength(3);
		} finally {
			vi.useRealTimers();
		}
	});
});

describe('errors', () => {
	afterEach(() => vi.restoreAllMocks());

	it('maps getUserMedia failures to clear states', () => {
		expect(mediaErrorKind({ name: 'NotAllowedError' })).toBe('denied');
		expect(mediaErrorKind({ name: 'NotFoundError' })).toBe('nodevice');
		expect(mediaErrorKind({ name: 'NotReadableError' })).toBe('busy');
		expect(mediaErrorKind(new Error('x'))).toBe('failed');
	});

	it('detects an insecure origin', () => {
		const md = { getUserMedia: () => {} };
		const ok = {
			isSecureContext: true,
			navigator: { mediaDevices: md },
			RTCPeerConnection: function () {}
		};
		expect(callSupport(ok)).toBe('ok');
		expect(callSupport({ ...ok, isSecureContext: false })).toBe('insecure');
		expect(callSupport({ ...ok, navigator: {} })).toBe('insecure');
	});

	it('a refused prompt leaves the call idle with the reason', async () => {
		const s = setup();
		s.media.fail.any = 'NotAllowedError';
		await s.engine.join({ audio: true, video: false });
		expect(s.engine.phase).toBe('idle');
		expect(s.engine.error).toBe('denied');
		expect(s.of('rtc.join')).toHaveLength(0);
	});

	it('an insecure page never prompts', async () => {
		const s = setup({ supported: false });
		await s.engine.join({ audio: true, video: true });
		expect(s.engine.error).toBe('insecure');
		expect(s.media.calls).toHaveLength(0);
	});

	it('a busy camera alone still joins with the microphone', async () => {
		const s = setup();
		s.media.fail.video = 'NotReadableError';
		await s.engine.join({ audio: true, video: true });
		expect(s.of('rtc.join')).toMatchObject([{ audio: true, video: false }]);
		expect(s.notices.at(-1)).toMatch(/camera is in use/);
	});

	it('a full call and a refused join are explained', async () => {
		const s = setup();
		await s.engine.join({ audio: false, video: false });
		s.engine.handle({ t: 'rtc.left', reason: 'full' });
		expect(s.engine.error).toBe('full');
		await s.engine.join({ audio: false, video: false });
		const id = s.of('rtc.join').at(-1)!.id;
		expect(s.engine.handle({ t: 'error', code: 'forbidden', message: 'No.', re: id })).toBe(true);
		expect(s.engine.error).toBe('forbidden');
		expect(s.engine.phase).toBe('idle');
	});

	it('an unplugged microphone falls back to the default one', async () => {
		const s = setup();
		s.engine.prefs.setDevice('mic', 'mic-1');
		await joined(s, [peer('p1', 'u1')]);
		const mic = s.engine.mic as unknown as FakeTrack;
		expect(mic.deviceId).toBe('mic-1');
		mic.unplug();
		await flush();
		const next = s.engine.mic as unknown as FakeTrack;
		expect(next).not.toBe(mic);
		expect(next.deviceId).toBe('default');
		expect(s.tx('p1', 'audio').sender.track).toBe(next);
		expect(s.notices.at(-1)).toMatch(/Switched to the default/);
	});
});

/* -------------------------------------------------------------------------------------- */
/* No captured track outlives its use                                                     */
/* -------------------------------------------------------------------------------------- */

const live = (s: ReturnType<typeof setup>, kind?: 'audio' | 'video') =>
	s.media.tracks.filter((t) => t.readyState === 'live' && (!kind || t.kind === kind));

/** Every track ever obtained is stopped, or is THE current track of its kind in a call. */
function expectNoLeak(s: ReturnType<typeof setup>, where = '') {
	const e = s.engine;
	for (const t of live(s)) {
		const current = t.kind === 'audio' ? e.mic : e.cam;
		expect(e.active && current === (t as unknown as MediaStreamTrack), `${where} ${t.id}`).toBe(
			true
		);
	}
	if (!e.active) expect([e.mic, e.cam], where).toEqual([null, null]);
	expect(live(s, 'audio').length, where).toBeLessThanOrEqual(1);
	expect(live(s, 'video').length, where).toBeLessThanOrEqual(1);
}

describe('local media lifecycle', () => {
	it('double-clicking the camera while the prompt is open, then off: no camera stays on', async () => {
		const s = setup();
		await joined(s, [peer('p1', 'u1')], { audio: false, video: false });
		s.media.deferred = true;
		const clicks = [s.engine.setCamera(true), s.engine.setCamera(true)];
		expect(s.media.pending).toHaveLength(1); // one prompt, not two
		expect(s.engine.pending('camera')).toBe(true);
		clicks.push(s.engine.setCamera(false));
		s.media.pending[0].grant();
		await Promise.all(clicks);
		await flush();
		expect(live(s, 'video')).toEqual([]);
		expect(s.engine.cam).toBeNull();
		expect(s.engine.video).toBe(false);
		expect(s.engine.pending('camera')).toBe(false);
		expect(s.of('rtc.state').filter((x) => x.video)).toEqual([]);
		expectNoLeak(s);
	});

	it('turning the camera on while the prompt is open leaves no camera when the call is left', async () => {
		const s = setup();
		await joined(s, [peer('p1', 'u1')], { audio: false, video: false });
		s.media.deferred = true;
		const p = s.engine.setCamera(true);
		s.engine.leave();
		expect(s.engine.phase).toBe('idle');
		s.media.pending[0].grant();
		await p;
		await flush();
		expect(live(s)).toEqual([]);
		expect(s.engine.cam).toBeNull();
		expectNoLeak(s);
	});

	it('turning the mic on while the prompt is open leaves no mic when the call is left', async () => {
		const s = setup();
		await joined(s, [peer('p1', 'u1')], { audio: false, video: false });
		s.media.deferred = true;
		const p = s.engine.setMic(true);
		s.engine.leave();
		s.media.pending[0].grant();
		await p;
		await flush();
		expect(live(s)).toEqual([]);
		expect(s.engine.mic).toBeNull();
		expectNoLeak(s);
	});

	it('toggles while a capture is pending settle on the latest choice', async () => {
		const s = setup();
		await joined(s, [peer('p1', 'u1')], { audio: false, video: false });
		s.media.deferred = true;
		const clicks = [s.engine.setCamera(true), s.engine.setCamera(false), s.engine.setCamera(true)];
		expect(s.media.pending).toHaveLength(1);
		s.media.pending[0].grant();
		await Promise.all(clicks);
		await flush();
		expect(live(s, 'video')).toHaveLength(1);
		expect(s.engine.cam).toBe(live(s, 'video')[0]);
		expect(s.engine.video).toBe(true);
		expect(s.tx('p1', 'video').sender.track).toBe(s.engine.cam);
		expectNoLeak(s);
	});

	it('a late answer from rtc.left, kick or destroy is released', async () => {
		for (const end of ['left', 'destroy', 'closed'] as const) {
			const s = setup();
			await joined(s, [peer('p1', 'u1')], { audio: false, video: false });
			s.media.deferred = true;
			const p = [s.engine.setMic(true), s.engine.setCamera(true)];
			if (end === 'left') s.engine.handle({ t: 'rtc.left', reason: 'forbidden' });
			else if (end === 'destroy') s.engine.destroy();
			else s.engine.connectionChanged('closed');
			for (const x of [...s.media.pending]) x.grant();
			await Promise.all(p);
			await flush();
			expect(live(s), end).toEqual([]);
			expectNoLeak(s, end);
		}
	});

	it('a prompt answered after leave and a new join belongs to neither call', async () => {
		const s = setup();
		s.media.deferred = true;
		const first = s.engine.join({ audio: true, video: true });
		s.engine.leave();
		const second = s.engine.join({ audio: true, video: false });
		expect(s.media.pending).toHaveLength(2);
		s.media.pending[1].grant(); // the second prompt first
		await flush();
		s.media.pending[0].grant(); // then the stale one
		await Promise.all([first, second]);
		await flush();
		expect(live(s, 'video')).toEqual([]);
		expect(live(s, 'audio')).toHaveLength(1);
		expect(s.engine.mic).toBe(live(s, 'audio')[0]);
		expect(s.of('rtc.join')).toMatchObject([{ audio: true, video: false }]);
		expectNoLeak(s);
	});

	it('switching the device stops the old track; a switch answered after leaving is released', async () => {
		const s = setup();
		await joined(s, [peer('p1', 'u1')], { audio: true, video: true });
		const [mic, cam] = [s.engine.mic, s.engine.cam] as unknown as FakeTrack[];
		await s.engine.selectDevice('camera', 'cam-1');
		expect(cam.readyState).toBe('ended');
		expect((s.engine.cam as unknown as FakeTrack).deviceId).toBe('cam-1');
		s.media.deferred = true;
		const p = s.engine.selectDevice('mic', 'mic-1');
		s.engine.leave();
		s.media.pending[0].grant();
		await p;
		await flush();
		expect(mic.readyState).toBe('ended');
		expect(live(s)).toEqual([]);
		expectNoLeak(s);
	});

	it('any interleaving of join, toggles, switches, leave and late prompts leaks nothing', async () => {
		// Small deterministic PRNG (mulberry32), so a failure can be replayed by its seed.
		const rng = (seed: number) => () => {
			seed = (seed + 0x6d2b79f5) | 0;
			let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
			t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
			return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
		};
		const ops = [
			'join',
			'mic',
			'cam',
			'switch',
			'leave',
			'joined',
			'left',
			'grant',
			'grant',
			'deny',
			'unplug',
			'reconnect',
			'destroy'
		] as const;
		for (let seed = 1; seed <= 150; seed++) {
			const r = rng(seed);
			const pick = <T>(xs: readonly T[]) => xs[Math.floor(r() * xs.length)];
			const s = setup();
			s.engine.handle(hello([peer('p1', 'u1')]));
			s.media.deferred = true;
			let answered = 0;
			let self = 0;
			const log: string[] = [];
			for (let step = 0; step < 40; step++) {
				const op = pick(ops);
				if (op === 'destroy' && r() > 0.2) continue;
				log.push(op);
				switch (op) {
					case 'join':
						void s.engine.join({ audio: r() < 0.6, video: r() < 0.5 });
						break;
					case 'mic':
						void s.engine.setMic(r() < 0.6);
						break;
					case 'cam':
						void s.engine.setCamera(r() < 0.6);
						break;
					case 'switch': {
						const kind = pick(['mic', 'camera'] as const);
						void s.engine.selectDevice(kind, pick([null, kind === 'mic' ? 'mic-1' : 'cam-1']));
						break;
					}
					case 'leave':
						s.engine.leave();
						break;
					case 'joined': {
						const joins = s.of('rtc.join');
						if (answered < joins.length) {
							answered++;
							const me = `s${++self}`;
							s.engine.handle({
								t: 'rtc.joined',
								self: me,
								peers: [peer('p1', 'u1')],
								iceServers: []
							});
							s.engine.handle({ t: 'rtc.peer', peer: peer(me, 'me') });
						}
						break;
					}
					case 'left':
						s.engine.handle({ t: 'rtc.left', reason: pick(['forbidden', 'moved'] as const) });
						break;
					case 'grant':
					case 'deny':
						if (s.media.pending.length) {
							const x = pick(s.media.pending);
							if (op === 'grant') x.grant();
							else x.deny(pick(['NotAllowedError', 'NotReadableError', 'NotFoundError']));
						}
						break;
					case 'unplug': {
						const t = pick([s.engine.mic, s.engine.cam]) as unknown as FakeTrack | null;
						t?.unplug();
						break;
					}
					case 'reconnect':
						s.setConnected(false);
						s.engine.connectionChanged('reconnecting');
						s.setConnected(true);
						s.engine.connectionChanged('open');
						s.engine.handle(hello([peer('p1', 'u1')]));
						answered = s.of('rtc.join').length - (s.engine.phase === 'joining' ? 1 : 0);
						break;
					case 'destroy':
						s.engine.destroy();
						break;
				}
				await flush();
				expectNoLeak(s, `seed ${seed}: ${log.join(' ')}`);
			}
			// Every prompt still open is answered (late), in some order.
			for (let i = 0; s.media.pending.length && i < 20; i++) {
				const x = pick(s.media.pending);
				if (r() < 0.8) x.grant();
				else x.deny(pick(['NotAllowedError', 'NotFoundError']));
				await flush();
				expectNoLeak(s, `seed ${seed} (late): ${log.join(' ')}`);
			}
			s.engine.leave();
			await flush();
			expect(live(s), `seed ${seed}: ${log.join(' ')}`).toEqual([]);
		}
	});
});

/* -------------------------------------------------------------------------------------- */
/* Join replies and call-control limits                                                   */
/* -------------------------------------------------------------------------------------- */

describe('join replies', () => {
	it('join → leave → join within one round trip ends in the call', async () => {
		const s = setup();
		s.engine.handle(hello([peer('p1', 'u1')]));
		await s.engine.join({ audio: false, video: false });
		s.engine.leave();
		await s.engine.join({ audio: false, video: false });
		expect(s.of('rtc.join')).toHaveLength(2);
		// The server answers in order: the first session starts and ends, then the second.
		s.engine.handle({ t: 'rtc.joined', self: 'pA', peers: [peer('p1', 'u1')], iceServers: [] });
		s.engine.handle({ t: 'rtc.peer', peer: peer('pA', 'me') });
		expect(s.engine.phase).toBe('joining');
		expect(s.engine.roster.has('pA')).toBe(false);
		s.engine.handle({ t: 'rtc.peer.gone', peerId: 'pA' });
		expect(s.engine.phase).toBe('joining');
		s.engine.handle({ t: 'rtc.joined', self: 'pB', peers: [peer('p1', 'u1')], iceServers: [] });
		s.engine.handle({ t: 'rtc.peer', peer: peer('pB', 'me') });
		await flush();
		expect(s.engine.phase).toBe('in');
		expect(s.engine.selfId).toBe('pB');
		expect([...s.engine.links.keys()]).toEqual(['p1']);
		expect(s.of('rtc.leave')).toHaveLength(1);
	});

	it('a join answered after leaving is ended once, without a second leave', async () => {
		const s = setup();
		await s.engine.join({ audio: false, video: false });
		s.engine.leave();
		s.engine.handle({ t: 'rtc.joined', self: 'pA', peers: [], iceServers: [] });
		expect(s.engine.phase).toBe('idle');
		expect(s.of('rtc.leave')).toHaveLength(1);
		// A join that was never followed by a leave (ended locally) is ended on the server.
		const t = setup();
		await t.engine.join({ audio: false, video: false });
		t.engine.connectionChanged('closed');
		t.engine.handle({ t: 'rtc.joined', self: 'pA', peers: [], iceServers: [] });
		expect(t.of('rtc.leave')).toHaveLength(1);
	});

	it('errors and "full" of a superseded join do not end the current attempt', async () => {
		const s = setup();
		await s.engine.join({ audio: false, video: false });
		const first = s.of('rtc.join')[0].id;
		s.engine.leave();
		await s.engine.join({ audio: false, video: false });
		expect(s.engine.handle({ t: 'error', code: 'forbidden', message: 'x', re: first })).toBe(true);
		expect(s.engine.phase).toBe('joining');
		s.engine.handle({ t: 'rtc.left', reason: 'full' });
		expect(s.engine.phase).toBe('idle');
		expect(s.engine.error).toBe('full');
	});

	it('a rate-limited join returns to idle with a clear message', async () => {
		const s = setup();
		await s.engine.join({ audio: true, video: false });
		const mic = s.engine.mic as unknown as FakeTrack;
		const id = s.of('rtc.join')[0].id;
		const handled = s.engine.handle({
			t: 'error',
			code: 'rate_limited',
			message: 'Slow down a little.',
			re: id
		});
		expect(handled).toBe(true);
		expect(s.engine.phase).toBe('idle');
		expect(s.engine.error).toBe('rate_limited');
		expect(mic.readyState).toBe('ended');
	});

	it('refuses a join locally before the server would (6 per 10 s)', async () => {
		let now = 1_000_000;
		const s = setup({ now: () => now });
		for (let i = 0; i < JOIN_LIMIT; i++) {
			await s.engine.join({ audio: false, video: false });
			s.engine.leave();
			now += 1000;
		}
		await s.engine.join({ audio: false, video: false });
		expect(s.engine.phase).toBe('idle');
		expect(s.engine.error).toBe('rate_limited');
		expect(s.of('rtc.join')).toHaveLength(JOIN_LIMIT);
		now += 10_000;
		await s.engine.join({ audio: false, video: false });
		expect(s.engine.phase).toBe('joining');
		// Per socket: ten call-control messages in 5 s, one always kept for the leave.
		const t = setup({ now: () => now });
		for (let i = 0; i < 5; i++) {
			await t.engine.join({ audio: false, video: false });
			t.engine.leave();
		}
		await t.engine.join({ audio: false, video: false });
		expect(t.engine.error).toBe('rate_limited');
		expect(s.engine.error).toBeNull();
	});

	it('coalesces rtc.state and stays within the call-control budget', async () => {
		vi.useFakeTimers();
		try {
			const s = setup();
			await joined(s, [peer('p1', 'u1')]);
			for (let i = 0; i < 30; i++) await s.engine.setMic(i % 2 === 1);
			const control = () => s.sent.filter((c) => c.t !== 'rtc.signal').length;
			expect(control()).toBeLessThanOrEqual(CONTROL_LIMIT - 2);
			expect(s.engine.audio).toBe(true);
			await vi.advanceTimersByTimeAsync(5100);
			// The latest state gets through once the window has room again.
			expect(s.of('rtc.state').at(-1)).toMatchObject({ audio: true });
			// Re-sending the same state is never needed.
			const n = s.of('rtc.state').length;
			await s.engine.setMic(true);
			expect(s.of('rtc.state')).toHaveLength(n);
		} finally {
			vi.useRealTimers();
		}
	});

	it('a rate-limited rtc.state is said again; a rate-limited leave is retried', async () => {
		vi.useFakeTimers();
		try {
			const s = setup();
			await joined(s, [peer('p1', 'u1')]);
			await s.engine.setMic(false);
			const st = s.of('rtc.state').at(-1)!;
			expect(s.engine.handle({ t: 'error', code: 'rate_limited', message: 'x', re: st.id })).toBe(
				true
			);
			expect(s.notices.at(-1)).toBe(RATE_TEXT);
			await vi.advanceTimersByTimeAsync(5100);
			expect(s.of('rtc.state')).toHaveLength(2);
			expect(s.of('rtc.state').at(-1)).toMatchObject({ audio: false });

			s.engine.leave();
			const lv = s.of('rtc.leave')[0];
			expect(s.engine.handle({ t: 'error', code: 'rate_limited', message: 'x', re: lv.id })).toBe(
				true
			);
			await vi.advanceTimersByTimeAsync(5100);
			expect(s.of('rtc.leave')).toHaveLength(2);
		} finally {
			vi.useRealTimers();
		}
	});
});

describe('connection problems', () => {
	it('a configuration the browser rejects ends the call with an explanation', async () => {
		class BadPeer {
			constructor() {
				throw Object.assign(new Error('bad ICE server'), { name: 'InvalidAccessError' });
			}
		}
		const s = setup({ Peer: BadPeer as unknown as typeof RTCPeerConnection });
		await joined(s, [peer('p1', 'u1')]);
		expect(s.engine.phase).toBe('idle');
		expect(s.engine.error).toBe('failed');
		expect(s.engine.errorDetail).toBe(ICE_TEXT);
		expect(s.notices.at(-1)).toBe(ICE_TEXT);
		expect(s.of('rtc.leave')).toHaveLength(1);
		expect(live(s)).toEqual([]);
		// The same for a newcomer's offer.
		const t = setup({ Peer: BadPeer as unknown as typeof RTCPeerConnection });
		await joined(t, []);
		t.engine.handle({ t: 'rtc.peer', peer: peer('p9', 'u9') });
		t.engine.handle({
			t: 'rtc.signal',
			from: 'p9',
			data: { description: { type: 'offer', sdp: 'o' } }
		});
		expect(t.engine.phase).toBe('idle');
		expect(t.engine.errorDetail).toBe(ICE_TEXT);
	});

	it('a link that never connects counts as failed: one restart, then "Try again"', async () => {
		vi.useFakeTimers();
		try {
			const s = setup();
			await joined(s, [peer('p1', 'u1')]);
			await answer(s, 'p1');
			const pc = s.pcOf('p1');
			// Candidates lost: ICE stays "checking" forever.
			pc.setIce('checking');
			await vi.advanceTimersByTimeAsync(CONNECT_TIMEOUT_MS - 100);
			expect(s.engine.linkState('p1')).toBe('connecting');
			expect(pc.restarts).toBe(0);
			await vi.advanceTimersByTimeAsync(200);
			await vi.advanceTimersByTimeAsync(60);
			expect(pc.restarts).toBe(1);
			expect(s.engine.linkState('p1')).toBe('connecting');
			await vi.advanceTimersByTimeAsync(CONNECT_TIMEOUT_MS);
			expect(s.engine.linkState('p1')).toBe('failed');
			s.engine.retry('p1');
			expect(s.engine.linkState('p1')).toBe('connecting');
			// Connected in time: no timeout.
			pc.setIce('connected');
			await vi.advanceTimersByTimeAsync(CONNECT_TIMEOUT_MS * 2);
			expect(s.engine.linkState('p1')).toBe('connected');
		} finally {
			vi.useRealTimers();
		}
	});
});
