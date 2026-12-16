/**
 * One WebRTC connection to one other participant of the room's call (ARCHITECTURE §15).
 *
 * - One audio and one video transceiver, `sendrecv`, for the whole life of the connection:
 *   the newcomer (initiator) adds them up front and offers; the other side gets them from
 *   that offer. Microphone / camera on and off is `replaceTrack` — never a renegotiation.
 * - The rare renegotiation (an ICE restart) follows the "perfect negotiation" pattern: the
 *   peer with the greater `peerId` (plain string comparison) is the polite one and rolls back
 *   its own offer on glare; the impolite one ignores the colliding offer.
 * - ICE `failed` → one ICE restart after a short backoff; failing again marks the link
 *   `failed` (the tile offers a retry, which restarts ICE once more). A link that hasn't
 *   connected within `CONNECT_TIMEOUT_MS` (offers or candidates lost on the way, so ICE never
 *   even fails) is treated the same way; an own offer still waiting for its answer is rolled
 *   back first so the restart can make a new one.
 * - Signals are processed strictly in arrival order.
 */
import type { RtcSignalData } from '../api/types';

export type LinkState = 'connecting' | 'connected' | 'failed';

export type LocalTracks = { audio: MediaStreamTrack | null; video: MediaStreamTrack | null };

export type PeerLinkOptions = {
	peerId: string;
	selfId: string;
	iceServers: RTCIceServer[];
	/** We joined after them: add the transceivers and send the first offer. */
	initiator: boolean;
	send: (data: RtcSignalData) => void;
	/** The tracks to send right now (the microphone track may be disabled = muted). */
	tracks: () => LocalTracks;
	/** Video send bitrate cap (bit/s) for the current call size. */
	videoBitrate: () => number;
	/** State or remote tracks changed. */
	onChange: () => void;
	Peer: typeof RTCPeerConnection;
	MediaStreamImpl: typeof MediaStream;
	/** Delay before the ICE restart after a failure. */
	restartDelayMs?: number;
	/** Time to reach "connected" before the attempt counts as failed. */
	connectTimeoutMs?: number;
	log?: (msg: string, e?: unknown) => void;
};

export const RESTART_DELAY_MS = 1500;
/** Automatic ICE restarts before the link is marked failed. */
export const MAX_AUTO_RESTARTS = 1;
/** A link that hasn't connected after this long counts as failed. */
export const CONNECT_TIMEOUT_MS = 15_000;

/** "polite = greater peerId by plain string comparison" (PROTOCOL §5.3). */
export function isPolite(selfId: string, peerId: string): boolean {
	return selfId > peerId;
}

export class PeerLink {
	readonly peerId: string;
	readonly polite: boolean;
	readonly pc: RTCPeerConnection;
	/** Remote audio + video of this person (tracks appear as the transceivers do). */
	readonly stream: MediaStream;
	state: LinkState = 'connecting';
	/** Negotiations started by this side (offers sent). */
	offers = 0;

	#o: PeerLinkOptions;
	#audio: RTCRtpTransceiver | null = null;
	#video: RTCRtpTransceiver | null = null;
	#makingOffer = false;
	#ignoreOffer = false;
	#answerPending = false;
	#chain: Promise<void> = Promise.resolve();
	#restarts = 0;
	#restartTimer: ReturnType<typeof setTimeout> | null = null;
	#connectTimer: ReturnType<typeof setTimeout> | null = null;
	#appliedBitrate = 0;
	#closed = false;

	constructor(o: PeerLinkOptions) {
		this.#o = o;
		this.peerId = o.peerId;
		this.polite = isPolite(o.selfId, o.peerId);
		this.stream = new o.MediaStreamImpl();
		// Throws for a configuration the browser rejects (bad ICE server entry): the caller ends
		// the call.
		const pc = new o.Peer({ iceServers: o.iceServers });
		this.pc = pc;
		try {
			this.#setup(pc);
		} catch (e) {
			this.close();
			throw e;
		}
	}

	#setup(pc: RTCPeerConnection) {
		const o = this.#o;
		pc.ontrack = (e) => this.#addRemote(e.track);
		pc.onicecandidate = (e) => {
			if (e.candidate && !this.#closed) this.#o.send({ candidate: e.candidate.toJSON() });
		};
		pc.onnegotiationneeded = () => void this.#negotiate();
		pc.oniceconnectionstatechange = () => this.#onIceState();
		pc.onconnectionstatechange = () => this.#onIceState();
		pc.onsignalingstatechange = () => {
			if (pc.signalingState === 'stable') this.applyBitrate();
		};
		if (o.initiator) {
			this.#audio = pc.addTransceiver('audio', { direction: 'sendrecv' });
			this.#video = pc.addTransceiver('video', { direction: 'sendrecv' });
			for (const t of [this.#audio, this.#video]) this.#addRemote(t.receiver.track);
			void this.#attachTracks();
		}
		this.#armConnect();
	}

	get closed() {
		return this.#closed;
	}

	/** Handles one `rtc.signal` from this peer (in order). */
	signal(data: RtcSignalData): Promise<void> {
		const run = this.#chain.then(() => this.#handle(data));
		this.#chain = run.catch((e: unknown) => this.#o.log?.('signal failed', e));
		return this.#chain;
	}

	/** Puts the current local tracks on the senders (mic / camera toggled or device switched). */
	async updateTracks(): Promise<void> {
		await this.#attachTracks();
	}

	/** Re-applies the video bitrate cap when the call size crossed the boundary. */
	applyBitrate() {
		const tx = this.#video;
		if (!tx || this.#closed) return;
		const want = this.#o.videoBitrate();
		if (want === this.#appliedBitrate) return;
		const sender = tx.sender;
		const params = sender.getParameters();
		// Before the first negotiation there are no encodings yet; applied once stable.
		if (!params.encodings?.length) return;
		for (const enc of params.encodings) enc.maxBitrate = want;
		this.#appliedBitrate = want;
		sender.setParameters(params).catch((e: unknown) => {
			this.#appliedBitrate = 0;
			this.#o.log?.('setParameters failed', e);
		});
	}

	/** The video bitrate last applied (0 = none yet). */
	get bitrate() {
		return this.#appliedBitrate;
	}

	/** Manual retry from the tile: one more ICE restart. */
	retry() {
		if (this.#closed) return;
		this.#restarts = 0;
		this.#setState('connecting');
		this.#armConnect();
		this.#restartIce();
	}

	close() {
		if (this.#closed) return;
		this.#closed = true;
		if (this.#restartTimer) clearTimeout(this.#restartTimer);
		this.#restartTimer = null;
		this.#clearConnect();
		const pc = this.pc;
		pc.ontrack = pc.onicecandidate = pc.onnegotiationneeded = null;
		pc.oniceconnectionstatechange = pc.onconnectionstatechange = pc.onsignalingstatechange = null;
		try {
			pc.close();
		} catch {
			/* already closed */
		}
		for (const t of this.stream.getTracks()) this.stream.removeTrack(t);
	}

	/* ---------------------------------------------------------------------------------- */

	async #handle({ description, candidate }: RtcSignalData) {
		if (this.#closed) return;
		const pc = this.pc;
		// Every await below may outlive the link: nothing is sent or touched once it is closed.
		if (description) {
			const readyForOffer =
				!this.#makingOffer && (pc.signalingState === 'stable' || this.#answerPending);
			const collision = description.type === 'offer' && !readyForOffer;
			this.#ignoreOffer = !this.polite && collision;
			if (this.#ignoreOffer) return;
			this.#answerPending = description.type === 'answer';
			// A polite peer's own pending offer is rolled back implicitly.
			await pc.setRemoteDescription(description);
			this.#answerPending = false;
			if (this.#closed) return;
			if (description.type === 'offer') {
				this.#adoptTransceivers();
				await this.#attachTracks();
				if (this.#closed) return;
				await pc.setLocalDescription();
				this.#sendDescription();
			}
		} else if (candidate) {
			try {
				await pc.addIceCandidate(candidate);
			} catch (e) {
				// Candidates of an offer we ignored are expected to fail.
				if (!this.#ignoreOffer) this.#o.log?.('addIceCandidate failed', e);
			}
		}
	}

	/** Answerer: the transceivers come from the offer; make them send as well. */
	#adoptTransceivers() {
		for (const t of this.pc.getTransceivers()) {
			const kind = t.receiver.track?.kind;
			if (kind === 'audio' && !this.#audio) this.#audio = t;
			else if (kind === 'video' && !this.#video) this.#video = t;
		}
		for (const t of [this.#audio, this.#video]) {
			if (!t) continue;
			if (t.direction !== 'sendrecv') t.direction = 'sendrecv';
			this.#addRemote(t.receiver.track);
		}
	}

	async #attachTracks() {
		if (this.#closed) return;
		const { audio, video } = this.#o.tracks();
		const jobs: Promise<void>[] = [];
		if (this.#audio && this.#audio.sender.track !== audio)
			jobs.push(this.#audio.sender.replaceTrack(audio));
		if (this.#video && this.#video.sender.track !== video)
			jobs.push(this.#video.sender.replaceTrack(video));
		try {
			await Promise.all(jobs);
		} catch (e) {
			this.#o.log?.('replaceTrack failed', e);
		}
	}

	async #negotiate() {
		if (this.#closed) return;
		try {
			this.#makingOffer = true;
			await this.pc.setLocalDescription();
			if (this.#closed) return;
			this.offers++;
			this.#sendDescription();
		} catch (e) {
			this.#o.log?.('offer failed', e);
		} finally {
			this.#makingOffer = false;
		}
	}

	#sendDescription() {
		const d = this.pc.localDescription;
		if (d && !this.#closed) this.#o.send({ description: { type: d.type, sdp: d.sdp } });
	}

	#addRemote(track: MediaStreamTrack | null | undefined) {
		if (!track || this.#closed) return;
		if (!this.stream.getTracks().includes(track)) {
			this.stream.addTrack(track);
			this.#o.onChange();
		}
	}

	#onIceState() {
		if (this.#closed) return;
		const ice = this.pc.iceConnectionState;
		const conn = this.pc.connectionState;
		if (ice === 'connected' || ice === 'completed' || conn === 'connected') {
			this.#restarts = 0;
			this.#clearConnect();
			this.#setState('connected');
			this.applyBitrate();
		} else if (ice === 'failed' || conn === 'failed') {
			this.#failed();
		}
	}

	/** ICE failed, or the link didn't connect in time: restart once, then give up. */
	#failed() {
		if (this.#closed) return;
		if (this.#restarts < MAX_AUTO_RESTARTS) {
			this.#restarts++;
			this.#setState('connecting');
			this.#armConnect();
			if (this.#restartTimer) clearTimeout(this.#restartTimer);
			this.#restartTimer = setTimeout(() => {
				this.#restartTimer = null;
				this.#restartIce();
			}, this.#o.restartDelayMs ?? RESTART_DELAY_MS);
		} else {
			this.#clearConnect();
			this.#setState('failed');
		}
	}

	#armConnect() {
		this.#clearConnect();
		if (this.#closed) return;
		this.#connectTimer = setTimeout(() => {
			this.#connectTimer = null;
			if (this.state === 'connecting') this.#failed();
		}, this.#o.connectTimeoutMs ?? CONNECT_TIMEOUT_MS);
	}

	#clearConnect() {
		if (this.#connectTimer) clearTimeout(this.#connectTimer);
		this.#connectTimer = null;
	}

	#restartIce() {
		if (this.#closed) return;
		// Our own offer was never answered (lost): take it back, or no new offer can be made.
		if (this.pc.signalingState === 'have-local-offer' && !this.#makingOffer) {
			const run = this.#chain.then(async () => {
				if (this.#closed) return;
				if (this.pc.signalingState === 'have-local-offer')
					await this.pc.setLocalDescription({ type: 'rollback' });
				if (!this.#closed) this.pc.restartIce();
			});
			this.#chain = run.catch((e: unknown) => this.#o.log?.('restart failed', e));
			return;
		}
		// Fires negotiationneeded → a new offer with fresh ICE credentials (either side may do it).
		this.pc.restartIce();
	}

	#setState(s: LinkState) {
		if (this.state === s) return;
		this.state = s;
		this.#o.onChange();
	}
}
