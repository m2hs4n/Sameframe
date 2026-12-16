import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { RtcPeer, ServerMessage } from '../api/types';
import { CallEngine, type CallCommand } from './engine';
import { FakeMediaDevices, FakeMediaStream, FakePeer, FakeTrack, flush } from './fakes';
import { BITRATE_LARGE, BITRATE_SMALL, callSupport, mediaErrorKind } from './media';
import { isPolite, PeerLink } from './peer';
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

function setup(opts: { supported?: boolean } = {}) {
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
		Peer: FakePeer as unknown as typeof RTCPeerConnection,
		MediaStreamImpl: FakeMediaStream as unknown as typeof MediaStream,
		mediaDevices: media as unknown as MediaDevices,
		supported: () => opts.supported ?? true,
		restartDelayMs: 50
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
			expect(pc.restarts).toBe(2);
			expect(s.engine.linkState('p1')).toBe('connecting');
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
