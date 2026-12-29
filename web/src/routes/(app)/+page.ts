import type { PageLoad } from './$types';

// `/` is the rooms dashboard, or the landing page for signed-out visitors in production mode.
// Each is its own chunk: the landing page never downloads the app, and the reverse.
export const load: PageLoad = async ({ parent }) => {
	const { landing } = await parent();
	const View = landing
		? (await import('#lib/components/landing/Landing.svelte')).default
		: (await import('#lib/components/rooms/Dashboard.svelte')).default;
	return { View };
};
