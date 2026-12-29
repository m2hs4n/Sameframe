import { currentUser, requireAccount } from '#lib/guard.ts';
import { site } from '#lib/site.svelte.ts';
import type { LayoutLoad } from './$types';

// Every page in (app) needs a signed-in account; anonymous visitors go to /login?next=…
// Exception (HOSTED §12.1): in hosted mode `/` is the landing page for signed-out visitors.
// The app frame (shell, upload tray) is loaded only for the app, so the landing page's bundle
// stays free of it.
export const load: LayoutLoad = async ({ url }) => {
	// Layout loads run in parallel: wait for the root layout's site facts.
	await site.load();
	if (url.pathname === '/' && site.hosted && !(await currentUser())) {
		return { landing: true as const, Frame: null };
	}
	await requireAccount(url);
	const Frame = (await import('#lib/components/shell/AppFrame.svelte')).default;
	return { landing: false as const, Frame };
};
