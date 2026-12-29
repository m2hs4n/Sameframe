import { error, redirect } from '@sveltejs/kit';
import { ApiError } from './api/client';
import type { User } from './api/types';
import { site } from './site.svelte';
import { session, type Capability } from './session.svelte';

/**
 * Route guards for `+layout.ts` / `+page.ts` load functions.
 *
 * ```ts
 * export const load = ({ url }) => requireUser(url);
 * export const load = ({ url }) => requireCapability('download', url);
 * ```
 */

/** The signed-in user or null; a server that cannot be reached becomes the 503 error page. */
export async function currentUser(): Promise<User | null> {
	try {
		return await session.ensure();
	} catch (e) {
		const message =
			e instanceof ApiError
				? e.message
				: 'Can’t reach the server. Check your connection and try again.';
		error(503, { message, code: 'network' });
	}
}

export async function requireUser(url: URL): Promise<User> {
	const user = await currentUser();
	if (!user) {
		const next = url.pathname + url.search;
		redirect(307, next === '/' ? '/login' : `/login?next=${encodeURIComponent(next)}`);
	}
	return user;
}

/**
 * Signed in with an account. A guest (PRODUCTION §3.3) may only be in the room of its link; every
 * other page explains that instead of failing on 403s from the server.
 */
export async function requireAccount(url: URL): Promise<User> {
	const user = await requireUser(url);
	if (user.guest) {
		error(403, {
			message:
				'You joined a room as a guest, which only opens that room. Create an account to use the rest.',
			code: 'forbidden'
		});
	}
	return user;
}

/** Signed in AND holding a capability (`'admin'` for admin-only pages); otherwise 403 page. */
export async function requireCapability(cap: Capability, url: URL): Promise<User> {
	const user = await requireAccount(url);
	if (!session.can(cap)) {
		error(403, {
			message:
				cap === 'admin'
					? 'Only administrators can open this page.'
					: cap === 'download' && site.production
						? 'Your plan doesn’t include downloads. You can change it under Plans.'
						: 'Your account doesn’t have access to this page. Ask an administrator.',
			code: 'forbidden'
		});
	}
	return user;
}
