/**
 * Local call preferences, persisted in localStorage (never sent anywhere): chosen devices,
 * how to enter the call, the call volume, and per-person volume / "mute for me" by user id.
 */

export type DeviceKind = 'mic' | 'camera' | 'speaker';

export type PersonPref = { volume: number; muted: boolean };

export type CallPrefsData = {
	devices: Partial<Record<DeviceKind, string>>;
	/** Join toggles: microphone on, camera off by default (DESIGN §8.2). */
	join: { audio: boolean; video: boolean };
	/** Master call volume 0 … 1 (separate from the film's volume). */
	volume: number;
	people: Record<string, PersonPref>;
};

export const CALL_PREFS_KEY = 'sameframe.call';

const clamp01 = (v: unknown, d: number) =>
	typeof v === 'number' && Number.isFinite(v) ? Math.min(1, Math.max(0, v)) : d;

export function defaultPrefs(): CallPrefsData {
	return { devices: {}, join: { audio: true, video: false }, volume: 1, people: {} };
}

/** Parses stored JSON defensively (anything odd falls back to the defaults). */
export function parsePrefs(raw: string | null): CallPrefsData {
	const d = defaultPrefs();
	if (!raw) return d;
	try {
		const v = JSON.parse(raw) as Partial<CallPrefsData> | null;
		if (!v || typeof v !== 'object') return d;
		const devices: CallPrefsData['devices'] = {};
		for (const k of ['mic', 'camera', 'speaker'] as const) {
			const id = v.devices?.[k];
			if (typeof id === 'string' && id.length <= 512) devices[k] = id;
		}
		const people: CallPrefsData['people'] = {};
		for (const [id, p] of Object.entries(v.people ?? {}).slice(0, 500)) {
			if (p && typeof p === 'object')
				people[id] = { volume: clamp01(p.volume, 1), muted: p.muted === true };
		}
		return {
			devices,
			join: { audio: v.join?.audio !== false, video: v.join?.video === true },
			volume: clamp01(v.volume, 1),
			people
		};
	} catch {
		return d;
	}
}

type StorageLike = Pick<Storage, 'getItem' | 'setItem'>;

function defaultStorage(): StorageLike | null {
	try {
		return typeof localStorage === 'undefined' ? null : localStorage;
	} catch {
		return null;
	}
}

export class CallPrefs {
	data: CallPrefsData;
	#storage: StorageLike | null;

	constructor(storage: StorageLike | null = defaultStorage()) {
		this.#storage = storage;
		let raw: string | null = null;
		try {
			raw = storage?.getItem(CALL_PREFS_KEY) ?? null;
		} catch {
			/* storage unavailable */
		}
		this.data = parsePrefs(raw);
	}

	device(kind: DeviceKind): string | null {
		return this.data.devices[kind] ?? null;
	}

	setDevice(kind: DeviceKind, id: string | null) {
		if (id) this.data.devices[kind] = id;
		else delete this.data.devices[kind];
		this.#save();
	}

	setJoin(join: { audio: boolean; video: boolean }) {
		this.data.join = { ...join };
		this.#save();
	}

	setVolume(v: number) {
		this.data.volume = clamp01(v, 1);
		this.#save();
	}

	person(userId: string): PersonPref {
		return this.data.people[userId] ?? { volume: 1, muted: false };
	}

	setPerson(userId: string, p: Partial<PersonPref>) {
		const next = { ...this.person(userId), ...p };
		next.volume = clamp01(next.volume, 1);
		if (next.volume === 1 && !next.muted) delete this.data.people[userId];
		else this.data.people[userId] = next;
		this.#save();
	}

	#save() {
		try {
			this.#storage?.setItem(CALL_PREFS_KEY, JSON.stringify(this.data));
		} catch {
			/* storage unavailable or full */
		}
	}
}
