// Runs synchronously in <head> so the correct theme is applied before first paint.
// Keep in sync with src/lib/theme.svelte.ts (storage key and values).
(function () {
	var pref = 'dark';
	try {
		pref = localStorage.getItem('sameframe.theme') || 'dark';
	} catch (e) {
		/* storage unavailable */
	}
	var theme = pref;
	if (pref === 'system') {
		theme = window.matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
	}
	if (theme !== 'light') theme = 'dark';
	var root = document.documentElement;
	root.setAttribute('data-theme', theme);
	var meta = document.querySelector('meta[name="theme-color"]');
	if (meta) meta.setAttribute('content', theme === 'light' ? '#f6f6f4' : '#0b0c0f');
})();
