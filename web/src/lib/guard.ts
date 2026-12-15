import { error, redirect } from '@sveltejs/kit';
import { ApiError } from './api/client';
import type { User } from './api/types';
import { session, type Capability } from './session.svelte';

/**
 * Route guards for `+layout.ts` / `+page.ts` load functions.
 *
 * ```ts
 * export const load = ({ url }) => requireUser(url);
 * export const load = ({ url }) => requireCapability('download', url);
 * ```
 */

export async function requireUser(url: URL): Promise<User> {
	let user: User | null;
	try {
		user = await session.ensure();
	} catch (e) {
		const message =
			e instanceof ApiError
				? e.message
				: 'Can’t reach the server. Check your connection and try again.';
		error(503, { message, code: 'network' });
	}
	if (!user) {
		const next = url.pathname + url.search;
		redirect(307, next === '/' ? '/login' : `/login?next=${encodeURIComponent(next)}`);
	}
	return user;
}

/** Signed in AND holding a capability (`'admin'` for admin-only pages); otherwise 403 page. */
export async function requireCapability(cap: Capability, url: URL): Promise<User> {
	const user = await requireUser(url);
	if (!session.can(cap)) {
		error(403, {
			message:
				cap === 'admin'
					? 'Only administrators can open this page.'
					: 'Your account doesn’t have access to this page. Ask an administrator.',
			code: 'forbidden'
		});
	}
	return user;
}
