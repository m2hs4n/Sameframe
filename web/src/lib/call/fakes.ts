/**
 * Test doubles for the call engine: a small but faithful model of `RTCPeerConnection`'s
 * signalling state machine (implicit offers / answers / rollback, transceivers, ICE restart),
 * `MediaStream`, tracks and `navigator.mediaDevices`. Used by the unit tests only.
 */

let trackSeq = 1;

export class FakeTrack {
	readonly id = `t${trackSeq++}`;
	enabled = true;
	readyState: 'live' | 'ended' = 'live';
	onended: (() => void) | null = null;
	stops = 0;
	readonly kind: 'audio' | 'video';
	readonly deviceId: string;
	constructor(kind: 'audio' | 'video', deviceId = 'default') {
		this.kind = kind;
		this.deviceId = deviceId;
	}
	stop() {
		this.stops++;
		this.readyState = 'ended';
	}
	getSettings() {
		return { deviceId: this.deviceId };
	}
	/** Simulates the device going away. */
	unplug() {
		this.readyState = 'ended';
		this.onended?.();
	}
}

export class FakeMediaStream {
	#tracks: FakeTrack[];
	constructor(tracks: FakeTrack[] = []) {
		this.#tracks = [...tracks];
	}
	getTracks() {
		return [...this.#tracks];
	}
	getAudioTracks() {
		return this.#tracks.filter((t) => t.kind === 'audio');
	}
	getVideoTracks() {
		return this.#tracks.filter((t) => t.kind === 'video');
	}
	addTrack(t: FakeTrack) {
		if (!this.#tracks.includes(t)) this.#tracks.push(t);
	}
	removeTrack(t: FakeTrack) {
		this.#tracks = this.#tracks.filter((x) => x !== t);
	}
}

export class FakeSender {
	track: FakeTrack | null = null;
	replaced: (FakeTrack | null)[] = [];
	params: { encodings: { maxBitrate?: number }[] } = { encodings: [] };
	replaceTrack(t: FakeTrack | null) {
		this.track = t;
		this.replaced.push(t);
		return Promise.resolve();
	}
	getParameters() {
		return structuredClone(this.params);
	}
	setParameters(p: { encodings: { maxBitrate?: number }[] }) {
		this.params = structuredClone(p);
		return Promise.resolve();
	}
}

export class FakeTransceiver {
	readonly sender = new FakeSender();
	readonly receiver: { track: FakeTrack };
	direction: RTCRtpTransceiverDirection;
	constructor(kind: 'audio' | 'video', direction: RTCRtpTransceiverDirection) {
		this.receiver = { track: new FakeTrack(kind, 'remote') };
		this.direction = direction;
	}
}

type Desc = { type: RTCSdpType; sdp: string };

export class FakePeer {
	static all: FakePeer[] = [];
	static seq = 1;
	readonly n = FakePeer.seq++;
	readonly config: RTCConfiguration;
	signalingState: RTCSignalingState = 'stable';
	iceConnectionState: RTCIceConnectionState = 'new';
	connectionState: RTCPeerConnectionState = 'new';
	localDescription: Desc | null = null;
	remoteDescription: Desc | null = null;
	transceivers: FakeTransceiver[] = [];
	candidates: RTCIceCandidateInit[] = [];
	rollbacks = 0;
	restarts = 0;
	closed = false;
	ontrack: ((e: { track: FakeTrack }) => void) | null = null;
	onicecandidate: ((e: { candidate: { toJSON(): RTCIceCandidateInit } | null }) => void) | null =
		null;
	onnegotiationneeded: (() => void) | null = null;
	oniceconnectionstatechange: (() => void) | null = null;
	onconnectionstatechange: (() => void) | null = null;
	onsignalingstatechange: (() => void) | null = null;
	#needed = false;
	#scheduled = false;
	#fired = new Set<FakeTransceiver>();
	#descs = 0;

	constructor(config: RTCConfiguration) {
		this.config = config;
		FakePeer.all.push(this);
	}

	addTransceiver(kind: 'audio' | 'video', init?: RTCRtpTransceiverInit) {
		const t = new FakeTransceiver(kind, init?.direction ?? 'sendrecv');
		this.transceivers.push(t);
		this.#needNegotiation();
		return t;
	}

	getTransceivers() {
		return [...this.transceivers];
	}

	setLocalDescription(d?: { type: 'rollback' }): Promise<void> {
		if (this.closed) return Promise.reject(new Error('closed'));
		if (d?.type === 'rollback') {
			if (this.signalingState !== 'have-local-offer') return Promise.resolve();
			this.rollbacks++;
			this.localDescription = null;
			this.#setSignaling('stable');
			return Promise.resolve();
		}
		if (this.signalingState === 'have-remote-offer') {
			this.localDescription = { type: 'answer', sdp: `answer-${this.n}-${++this.#descs}` };
			this.#negotiated();
			this.#setSignaling('stable');
		} else {
			this.localDescription = { type: 'offer', sdp: `offer-${this.n}-${++this.#descs}` };
			this.#setSignaling('have-local-offer');
		}
		queueMicrotask(() =>
			this.onicecandidate?.({
				candidate: { toJSON: () => ({ candidate: `cand-${this.n}`, sdpMid: '0' }) }
			})
		);
		return Promise.resolve();
	}

	setRemoteDescription(d: Desc): Promise<void> {
		if (this.closed) return Promise.reject(new Error('closed'));
		if (d.type === 'offer') {
			if (this.signalingState === 'have-local-offer') this.rollbacks++; // implicit rollback
			this.remoteDescription = d;
			if (!this.transceivers.length) {
				this.transceivers.push(
					new FakeTransceiver('audio', 'recvonly'),
					new FakeTransceiver('video', 'recvonly')
				);
			}
			this.#setSignaling('have-remote-offer');
			this.#fireTracks();
		} else if (d.type === 'answer') {
			if (this.signalingState !== 'have-local-offer')
				return Promise.reject(
					Object.assign(new Error('wrong state'), { name: 'InvalidStateError' })
				);
			this.remoteDescription = d;
			this.#negotiated();
			this.#setSignaling('stable');
			this.#fireTracks();
		}
		return Promise.resolve();
	}

	addIceCandidate(c: RTCIceCandidateInit): Promise<void> {
		if (!this.remoteDescription)
			return Promise.reject(Object.assign(new Error('no remote'), { name: 'InvalidStateError' }));
		this.candidates.push(c);
		return Promise.resolve();
	}

	restartIce() {
		this.restarts++;
		this.#needNegotiation();
	}

	/** Test helper: an offer we sent was answered (no `signal` round trip needed). */
	answered() {
		return this.setRemoteDescription({ type: 'answer', sdp: `answer-to-${this.n}` });
	}

	close() {
		this.closed = true;
		this.signalingState = 'closed';
	}

	/** Test helper: ICE state change. */
	setIce(state: RTCIceConnectionState) {
		this.iceConnectionState = state;
		this.connectionState =
			state === 'connected' || state === 'completed'
				? 'connected'
				: state === 'failed'
					? 'failed'
					: 'connecting';
		this.oniceconnectionstatechange?.();
	}

	#negotiated() {
		for (const t of this.transceivers)
			if (!t.sender.params.encodings.length) t.sender.params = { encodings: [{}] };
	}

	#fireTracks() {
		for (const t of this.transceivers) {
			if (this.#fired.has(t)) continue;
			this.#fired.add(t);
			this.ontrack?.({ track: t.receiver.track });
		}
	}

	#setSignaling(s: RTCSignalingState) {
		this.signalingState = s;
		this.onsignalingstatechange?.();
		if (s === 'stable' && this.#needed) this.#needNegotiation();
	}

	#needNegotiation() {
		this.#needed = true;
		if (this.#scheduled) return;
		this.#scheduled = true;
		queueMicrotask(() => {
			this.#scheduled = false;
			if (this.closed || this.signalingState !== 'stable' || !this.#needed) return;
			this.#needed = false;
			this.onnegotiationneeded?.();
		});
	}
}

export class FakeMediaDevices {
	calls: MediaStreamConstraints[] = [];
	/** Error name to reject the next getUserMedia calls with (per kind, or both). */
	fail: Partial<Record<'audio' | 'video' | 'any', string>> = {};
	list: { kind: MediaDeviceKind; deviceId: string; label: string; groupId: string }[] = [
		{ kind: 'audioinput', deviceId: 'mic-1', label: 'Mic 1', groupId: 'g' },
		{ kind: 'videoinput', deviceId: 'cam-1', label: 'Cam 1', groupId: 'g' },
		{ kind: 'audiooutput', deviceId: 'spk-1', label: 'Speaker 1', groupId: 'g' }
	];
	/** Every track ever handed out. */
	tracks: FakeTrack[] = [];
	/**
	 * When set, getUserMedia waits (like an open permission prompt) until the test settles it
	 * with `grant(i)` / `deny(i)`; `pending` lists the unanswered requests in order.
	 */
	deferred = false;
	pending: { c: MediaStreamConstraints; grant: () => void; deny: (name?: string) => void }[] = [];
	#listeners = new Set<() => void>();

	getUserMedia(c: MediaStreamConstraints): Promise<FakeMediaStream> {
		this.calls.push(c);
		if (this.deferred) {
			return new Promise((resolve, reject) => {
				const entry = {
					c,
					grant: () => {
						this.pending = this.pending.filter((x) => x !== entry);
						this.#answer(c).then(resolve, reject);
					},
					deny: (name = 'NotAllowedError') => {
						this.pending = this.pending.filter((x) => x !== entry);
						reject(Object.assign(new Error(name), { name }));
					}
				};
				this.pending.push(entry);
			});
		}
		return this.#answer(c);
	}

	#answer(c: MediaStreamConstraints): Promise<FakeMediaStream> {
		const err = (name: string) => Promise.reject(Object.assign(new Error(name), { name }));
		if (this.fail.any) return err(this.fail.any);
		if (c.audio && this.fail.audio) return err(this.fail.audio);
		if (c.video && this.fail.video) return err(this.fail.video);
		const out: FakeTrack[] = [];
		const dev = (x: boolean | MediaTrackConstraints | undefined) => {
			const d = typeof x === 'object' ? (x.deviceId as { exact?: string } | undefined) : undefined;
			return d?.exact ?? 'default';
		};
		if (c.audio) out.push(new FakeTrack('audio', dev(c.audio)));
		if (c.video) out.push(new FakeTrack('video', dev(c.video)));
		this.tracks.push(...out);
		return Promise.resolve(new FakeMediaStream(out));
	}

	enumerateDevices() {
		return Promise.resolve(this.list.map((d) => ({ ...d, toJSON: () => d })));
	}

	addEventListener(_: string, fn: () => void) {
		this.#listeners.add(fn);
	}

	removeEventListener(_: string, fn: () => void) {
		this.#listeners.delete(fn);
	}

	/** Test helper: fire `devicechange`. */
	change() {
		for (const fn of this.#listeners) fn();
	}
}

/** Lets queued microtasks and promise chains run. */
export async function flush(rounds = 20) {
	for (let i = 0; i < rounds; i++) await Promise.resolve();
}
