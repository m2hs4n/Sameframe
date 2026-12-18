/**
 * Capture settings, error mapping and support checks for calls (ARCHITECTURE §15).
 * Framework-free; the browser globals are only touched when a function is called.
 */

/** Why the call can't start or had to stop. */
export type CallErrorKind =
	/** Not a secure origin (plain http on a LAN address): no camera / microphone API. */
	| 'insecure'
	/** The browser or the user refused access (`NotAllowedError`). */
	| 'denied'
	/** No microphone / camera (`NotFoundError`). */
	| 'nodevice'
	/** The device is in use by another app (`NotReadableError`). */
	| 'busy'
	/** The room's call is at its limit. */
	| 'full'
	/** The `call` permission is missing or was revoked. */
	| 'forbidden'
	/** The server refused call commands that came too fast (`error rate_limited`). */
	| 'rate_limited'
	| 'failed';

/** Microphone: the browser's voice processing keeps the film out of the call. */
export const AUDIO_CAPTURE = {
	echoCancellation: true,
	noiseSuppression: true,
	autoGainControl: true
} as const satisfies MediaTrackConstraints;

/** Camera: small and steady, so a mesh of 8 stays affordable. */
export const VIDEO_CAPTURE = {
	width: { ideal: 640 },
	height: { ideal: 360 },
	frameRate: { ideal: 24, max: 24 },
	facingMode: 'user'
} as const satisfies MediaTrackConstraints;

export function audioConstraints(deviceId?: string | null): MediaTrackConstraints {
	return deviceId ? { ...AUDIO_CAPTURE, deviceId: { exact: deviceId } } : { ...AUDIO_CAPTURE };
}

export function videoConstraints(deviceId?: string | null): MediaTrackConstraints {
	if (!deviceId) return { ...VIDEO_CAPTURE };
	// An explicit camera wins over the facing mode.
	const { width, height, frameRate } = VIDEO_CAPTURE;
	return { width, height, frameRate, deviceId: { exact: deviceId } };
}

/** Video send bitrate per peer: 600 kbit/s in a small call, 250 kbit/s above four peers. */
export const BITRATE_SMALL = 600_000;
export const BITRATE_LARGE = 250_000;
export const SMALL_CALL_PEERS = 4;

export function videoBitrate(peers: number): number {
	return peers <= SMALL_CALL_PEERS ? BITRATE_SMALL : BITRATE_LARGE;
}

/** Maps a `getUserMedia` failure to what the UI explains. */
export function mediaErrorKind(e: unknown): CallErrorKind {
	const name = (e as { name?: unknown } | null)?.name;
	switch (name) {
		case 'NotAllowedError':
		case 'PermissionDeniedError':
		case 'SecurityError':
			return 'denied';
		case 'NotFoundError':
		case 'DevicesNotFoundError':
		case 'OverconstrainedError':
			return 'nodevice';
		case 'NotReadableError':
		case 'TrackStartError':
		case 'AbortError':
			return 'busy';
		default:
			return 'failed';
	}
}

type SupportEnv = {
	isSecureContext?: boolean;
	navigator?: { mediaDevices?: { getUserMedia?: unknown } };
	RTCPeerConnection?: unknown;
};

/**
 * Whether this page can make calls. Browsers expose camera and microphone to secure origins
 * only (HTTPS, or localhost / 127.0.0.1).
 */
export function callSupport(env: SupportEnv = globalThis): 'ok' | 'insecure' {
	if (env.isSecureContext === false) return 'insecure';
	if (typeof env.navigator?.mediaDevices?.getUserMedia !== 'function') return 'insecure';
	if (typeof env.RTCPeerConnection !== 'function') return 'insecure';
	return 'ok';
}

/** Short explanations for each state (DESIGN §8.2). */
export const CALL_ERROR_TEXT: Record<CallErrorKind, string> = {
	insecure: 'Calls need HTTPS. Ask the admin to put Sameframe behind HTTPS.',
	denied:
		'Your browser blocked the microphone or camera. Allow it in the site settings (the icon left of the address), then try again.',
	nodevice: 'No microphone or camera found. Plug one in, or join with both switched off.',
	busy: 'Your microphone or camera is in use by another app. Close it and try again.',
	full: 'The call is full.',
	forbidden: 'Mic and camera are turned off for you in this room.',
	rate_limited: 'Too many attempts. Wait a few seconds.',
	failed: 'Couldn’t start the microphone or camera. Try again.'
};
