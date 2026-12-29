import { site } from '#lib/site.svelte.ts';
import type { LayoutLoad } from './$types';

// Sameframe's web app is a pure single-page app: the Rust server serves build/index.html for
// every unknown path and the router takes over in the browser.
export const ssr = false;
export const prerender = false;
export const trailingSlash = 'never';

// The site facts (mode, name, plans) decide what the first page shows; load them once before
// it renders. Never throws: an older or unreachable server leaves private-mode defaults.
export const load: LayoutLoad = async () => {
	await site.load();
};
