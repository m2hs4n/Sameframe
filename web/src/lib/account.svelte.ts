/**
 * The signed-in account's plan, limits and usage (`GET /api/account`, PRODUCTION §10.3), shared by
 * the dashboard, the billing page and settings. Loaded on demand and kept per user.
 */
import { goto } from '$app/navigation';
import { getAccount, openDemo } from './api/account';
import { errorMessage } from './api/client';
import type { Account } from './api/types';
import { isSubscriptionActive } from './billing/plans';
import { notifyError } from './plan-required';

class AccountStore {
	data = $state<Account | null>(null);
	error = $state<string | null>(null);
	#userId: string | null = null;
	#pending: Promise<Account | null> | null = null;

	/** Loads the account of `userId` unless already loaded for them. Never throws. */
	ensure(userId: string): Promise<Account | null> {
		if (this.#userId === userId && this.data) return Promise.resolve(this.data);
		if (this.#userId !== userId) {
			this.data = null;
			this.#pending = null;
		}
		this.#userId = userId;
		return (this.#pending ??= this.#fetch());
	}

	/** Reads it again (after a purchase, a redeemed code, a new room). Never throws. */
	refresh(): Promise<Account | null> {
		this.#pending = this.#fetch();
		return this.#pending;
	}

	set(a: Account) {
		this.data = a;
		this.error = null;
	}

	clear() {
		this.data = null;
		this.error = null;
		this.#userId = null;
		this.#pending = null;
	}

	/** An active plan right now (admins and private mode: `limits === null`, unlimited). */
	get hasPlan(): boolean {
		return isSubscriptionActive(this.data?.subscription);
	}

	async #fetch(): Promise<Account | null> {
		try {
			const a = await getAccount();
			this.set(a);
			return a;
		} catch (e) {
			this.error = errorMessage(e);
			return this.data;
		} finally {
			this.#pending = null;
		}
	}
}

export const account = new AccountStore();

/** "Try the demo": opens (or creates) the caller's demo room and goes there. */
export async function startDemo(): Promise<void> {
	try {
		const roomId = await openDemo();
		await goto(`/room/${encodeURIComponent(roomId)}`);
	} catch (e) {
		notifyError(e, 'The demo is not available right now.');
	}
}
