/** Local volume / mute (never synced), persisted in localStorage (DESIGN §6.4). */

const KEY = 'sameframe.volume';

function read(): { volume: number; muted: boolean } {
	try {
		const v = JSON.parse(localStorage.getItem(KEY) ?? 'null') as {
			volume?: unknown;
			muted?: unknown;
		} | null;
		const volume = typeof v?.volume === 'number' && v.volume >= 0 && v.volume <= 1 ? v.volume : 1;
		return { volume, muted: v?.muted === true };
	} catch {
		return { volume: 1, muted: false };
	}
}

class VolumePref {
	volume = $state(1);
	muted = $state(false);

	constructor() {
		if (typeof window === 'undefined') return;
		const v = read();
		this.volume = v.volume;
		this.muted = v.muted;
	}

	set(volume: number, muted = this.muted) {
		this.volume = Math.min(1, Math.max(0, volume));
		this.muted = muted;
		try {
			localStorage.setItem(KEY, JSON.stringify({ volume: this.volume, muted: this.muted }));
		} catch {
			/* storage unavailable */
		}
	}
}

export const volumePref = new VolumePref();
