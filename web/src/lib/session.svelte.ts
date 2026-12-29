import { goto } from '$app/navigation';
import { ApiError, setUnauthorizedHandler } from './api/client';
import * as auth from './api/auth';
import { events } from './api/events';
import type { CapabilityFlag, User } from './api/types';
import { site } from './site.svelte';
import { account } from './account.svelte';

/**
 * The signed-in user.
 *
 * - `session.user`     current user (null when signed out / unknown)
 * - `session.ensure()` loads `/auth/me` once (cached); used by route guards
 * - `session.can(cap)` capability check; admins can do everything
 * - `session.signOut()`
 */

export type Capability = 'createRooms' | 'upload' | 'download' | 'manageLibrary' | 'admin';

const FLAG: Record<Exclude<Capability, 'admin'>, CapabilityFlag> = {
	createRooms: 'canCreateRooms',
	upload: 'canUpload',
	download: 'canDownload',
	manageLibrary: 'canManageLibrary'
};

/** Pure capability check, usable with any User (e.g. rows in the admin table). */
export function userCan(user: User | null | undefined, cap: Capability): boolean {
	if (!user || user.disabled) return false;
	if (user.role === 'admin') return true;
	if (cap === 'admin') return false;
	return user[FLAG[cap]];
}

/** Paths that must never redirect to /login on a 401. */
export function isPublicPath(path: string) {
	return (
		path === '/login' ||
		path === '/signup' ||
		path === '/terms' ||
		path === '/privacy' ||
		path.startsWith('/invite/') ||
		path.startsWith('/g/')
	);
}

export function loginUrl(next?: string): string {
	const here = next ?? location.pathname + location.search + location.hash;
	return here && here !== '/' && !isPublicPath(location.pathname)
		? `/login?next=${encodeURIComponent(here)}`
		: '/login';
}

class Session {
	user = $state<User | null>(null);
	/** 'unknown' until the first /auth/me answer. */
	status = $state<'unknown' | 'signed-in' | 'signed-out'>('unknown');
	#pending: Promise<User | null> | null = null;

	get isAdmin(): boolean {
		return this.user?.role === 'admin';
	}

	can(cap: Capability): boolean {
		return userCan(this.user, cap);
	}

	/** Resolves with the current user, loading it once. Network errors propagate. */
	ensure(): Promise<User | null> {
		if (this.status !== 'unknown') return Promise.resolve(this.user);
		this.#pending ??= auth
			.me()
			.then((u) => {
				this.set(u);
				return u;
			})
			.catch((e: unknown) => {
				if (e instanceof ApiError && e.status === 401) {
					this.set(null);
					return null;
				}
				throw e;
			})
			.finally(() => {
				this.#pending = null;
			});
		return this.#pending;
	}

	/** Re-reads /auth/me (e.g. after an admin changed your capabilities). */
	async refresh(): Promise<void> {
		try {
			this.set(await auth.me());
		} catch (e) {
			if (e instanceof ApiError && e.status === 401) this.set(null);
		}
	}

	set(user: User | null) {
		this.user = user;
		this.status = user ? 'signed-in' : 'signed-out';
		if (!user) {
			events.close();
			account.clear();
		}
	}

	async signOut() {
		try {
			await auth.logout();
		} catch {
			/* signed out locally regardless */
		}
		this.set(null);
		// Production: back to the landing page; private: to sign in, as before.
		await goto(site.production ? '/' : '/login', { replace: true });
	}

	/**
	 * A guest session cannot sign in or sign up (the server answers 403, PRODUCTION §3.3): end it
	 * quietly first, which also deletes the guest.
	 */
	async endGuest(): Promise<void> {
		if (!this.user?.guest) return;
		try {
			await auth.logout();
		} catch {
			/* gone locally regardless */
		}
		this.set(null);
	}

	/** Called by the API client on any 401: forget the user and go to sign in. */
	handleUnauthorized = () => {
		if (this.status === 'signed-out' && isPublicPath(location.pathname)) return;
		this.set(null);
		if (!isPublicPath(location.pathname)) void goto(loginUrl(), { replace: true });
	};
}

export const session = new Session();
setUnauthorizedHandler(session.handleUnauthorized);
