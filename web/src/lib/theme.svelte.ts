/**
 * Theme preference: Dark / Light / System, persisted in localStorage.
 * static/theme-init.js applies the same logic before first paint — keep them in sync.
 */

export type ThemePref = 'dark' | 'light' | 'system';
export type ResolvedTheme = 'dark' | 'light';

const KEY = 'sameframe.theme';
const THEME_COLOR: Record<ResolvedTheme, string> = { dark: '#0b0c0f', light: '#f6f6f4' };

function readPref(): ThemePref {
	try {
		const v = localStorage.getItem(KEY);
		if (v === 'light' || v === 'dark' || v === 'system') return v;
	} catch {
		/* storage unavailable */
	}
	return 'dark';
}

function systemTheme(): ResolvedTheme {
	return typeof matchMedia !== 'undefined' && matchMedia('(prefers-color-scheme: light)').matches
		? 'light'
		: 'dark';
}

class Theme {
	pref = $state<ThemePref>('dark');
	resolved = $state<ResolvedTheme>('dark');

	constructor() {
		if (typeof window === 'undefined') return;
		this.pref = readPref();
		this.#apply();
		matchMedia('(prefers-color-scheme: light)').addEventListener('change', () => {
			if (this.pref === 'system') this.#apply();
		});
		// Keep several tabs in step.
		addEventListener('storage', (e) => {
			if (e.key === KEY) {
				this.pref = readPref();
				this.#apply();
			}
		});
	}

	set(pref: ThemePref) {
		this.pref = pref;
		try {
			localStorage.setItem(KEY, pref);
		} catch {
			/* storage unavailable */
		}
		this.#apply();
	}

	#apply() {
		const resolved = this.pref === 'system' ? systemTheme() : this.pref;
		this.resolved = resolved;
		document.documentElement.dataset.theme = resolved;
		document
			.querySelector('meta[name="theme-color"]')
			?.setAttribute('content', THEME_COLOR[resolved]);
	}
}

export const theme = new Theme();

export const THEME_OPTIONS: { value: ThemePref; label: string }[] = [
	{ value: 'dark', label: 'Dark' },
	{ value: 'light', label: 'Light' },
	{ value: 'system', label: 'System' }
];
