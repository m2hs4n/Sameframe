/**
 * Which YouTube player this viewer uses (ARCHITECTURE §5.4, DESIGN §9.1), remembered in the
 * browser: `native` — YouTube's own controls (the default); `sameframe` — Sameframe's control bar
 * over a shielded embed.
 */

export type YouTubeMode = 'native' | 'sameframe';

export const YOUTUBE_MODE_KEY = 'sameframe.youtube.mode';

function read(): YouTubeMode {
	try {
		return localStorage.getItem(YOUTUBE_MODE_KEY) === 'sameframe' ? 'sameframe' : 'native';
	} catch {
		return 'native';
	}
}

class YouTubeModePref {
	mode = $state<YouTubeMode>('native');

	constructor() {
		if (typeof window === 'undefined') return;
		this.mode = read();
	}

	set(mode: YouTubeMode) {
		this.mode = mode;
		try {
			localStorage.setItem(YOUTUBE_MODE_KEY, mode);
		} catch {
			/* storage unavailable */
		}
	}
}

export const youtubeMode = new YouTubeModePref();
