/** Sign-up form rules (PRODUCTION §3.1, §10.2). */
import { ApiError } from './api/client';

/** A plausible address; the server has the last word. */
export const EMAIL_RE = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

export function checkEmail(v: string): string | null {
	const t = v.trim();
	if (!t) return 'Enter your e-mail address.';
	if (t.length > 254) return 'Use at most 254 characters.';
	if (!EMAIL_RE.test(t)) return 'That doesn’t look like an e-mail address.';
	return null;
}

export type SignupErrorPlace = 'username' | 'email' | 'form' | 'closed';

/**
 * Where a failed sign-up's message belongs: a taken username or address next to its field
 * (the 409 names it in `error.field`; older answers only in the message), a closed sign-up
 * replaces the form.
 */
export function signupErrorPlace(e: unknown): SignupErrorPlace {
	if (!(e instanceof ApiError)) return 'form';
	if (e.code === 'signup_closed') return 'closed';
	if (e.field === 'username' || e.field === 'email') return e.field;
	if (e.status === 409 || e.status === 400) {
		const m = e.message.toLowerCase();
		if (/e-?mail|address/.test(m)) return 'email';
		if (/username|user name/.test(m)) return 'username';
	}
	return 'form';
}
