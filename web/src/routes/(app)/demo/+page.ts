import { error, redirect } from '@sveltejs/kit';
import { account } from '#lib/api';
import { ApiError } from '#lib/api';
import type { PageLoad } from './$types';

// `/demo` opens the visitor's demo room (PRODUCTION §6). Sign-up and sign-in carry "came from Try
// the demo" here, so the demo starts right after the account exists.
export const load: PageLoad = async ({ parent }) => {
	await parent();
	let roomId: string;
	try {
		roomId = await account.openDemo();
	} catch (e) {
		if (e instanceof ApiError && e.status === 404) {
			error(404, { message: 'There is no demo right now.', code: 'not_found' });
		}
		error(e instanceof ApiError ? e.status || 503 : 503, {
			message: e instanceof ApiError ? e.message : 'The demo could not be opened.',
			code: e instanceof ApiError ? e.code : 'network'
		});
	}
	redirect(307, `/room/${encodeURIComponent(roomId)}`);
};
