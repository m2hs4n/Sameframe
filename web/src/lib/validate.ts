/** Client-side mirrors of the server's validation rules (PROTOCOL §2.2, §2.4, §2.6). */

export const USERNAME_RE = /^[a-zA-Z0-9_.-]{3,32}$/;

/** Returns an error message, or null when valid. */
export function checkUsername(v: string): string | null {
	if (v.length < 3) return 'Use at least 3 characters.';
	if (v.length > 32) return 'Use at most 32 characters.';
	if (!USERNAME_RE.test(v)) return 'Use only letters, numbers, dots, dashes and underscores.';
	return null;
}

/** Below this length a password gets a neutral hint, never an error (DESIGN §9.3). */
export const SHORT_PASSWORD = 8;
export const SHORT_PASSWORD_HINT = 'Short passwords are easy to guess.';

/**
 * A new password against the server's minimum (`GET /meta`, default 1: anything non-empty).
 * Returns an error message, or null when valid.
 */
export function checkPassword(v: string, min = 1): string | null {
	if (!v.length) return 'Enter a password.';
	if (v.length < min) return `At least ${min} characters.`;
	if (v.length > 200) return 'Use at most 200 characters.';
	return null;
}

/**
 * The muted hint under a new-password field: the minimum when the server sets one, and a
 * neutral note for short passwords. Never blocks anything.
 */
export function passwordHint(v: string, min = 1): string | null {
	if (v.length >= min && v.length > 0 && v.length < SHORT_PASSWORD) return SHORT_PASSWORD_HINT;
	if (min > 1) return `At least ${min} characters.`;
	return null;
}

export function checkDisplayName(v: string): string | null {
	const t = v.trim();
	if (t.length < 1) return 'Enter a name.';
	if (t.length > 40) return 'Use at most 40 characters.';
	return null;
}

export function checkRoomName(v: string): string | null {
	const t = v.trim();
	if (t.length < 1) return 'Give the room a name.';
	if (t.length > 60) return 'Use at most 60 characters.';
	return null;
}

// eslint-disable-next-line no-control-regex
const BAD_NAME_CHARS = /[/\\\u0000-\u001f\u007f]/;

/** File and folder names: 1–200 chars, no `/`, `\` or control characters. */
export function checkItemName(v: string): string | null {
	const t = v.trim();
	if (t.length < 1) return 'Enter a name.';
	if (t.length > 200) return 'Use at most 200 characters.';
	if (BAD_NAME_CHARS.test(t)) return 'Names can’t contain / or \\.';
	return null;
}

export const HEX_COLOR_RE = /^#[0-9a-fA-F]{6}$/;

/** A random password for admin-created accounts (unambiguous characters). */
export function generatePassword(length = 16): string {
	const alphabet = 'ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz23456789';
	const bytes = new Uint32Array(length);
	crypto.getRandomValues(bytes);
	return Array.from(bytes, (b) => alphabet[b % alphabet.length]).join('');
}

// eslint-disable-next-line no-control-regex
const CONTROL_CHARS = /[\u0000-\u001f\u007f]/;

/**
 * A safe same-origin path to return to after signing in (`?next=`).
 * Rejects absolute URLs, protocol-relative `//host`, backslashes and control characters (the
 * URL parser strips tab / newline, so `/\t/host` would become `//host`), then resolves the
 * path against this origin and keeps only path, query and hash.
 */
export function safeNext(
	next: string | null | undefined,
	fallback = '/',
	origin: string = typeof location !== 'undefined' ? location.origin : 'http://localhost'
): string {
	if (
		!next ||
		!next.startsWith('/') ||
		next.startsWith('//') ||
		next.includes('\\') ||
		CONTROL_CHARS.test(next)
	) {
		return fallback;
	}
	let url: URL;
	try {
		url = new URL(next, origin);
	} catch {
		return fallback;
	}
	if (url.origin !== new URL(origin).origin) return fallback;
	const path = url.pathname + url.search + url.hash;
	if (path.startsWith('/login') || path.startsWith('/signup') || path.startsWith('/invite/')) {
		return fallback;
	}
	return path;
}

/**
 * Extracts a room id from what someone pasted into "Join by link or code":
 * a full room link (`https://host/room/abc123?x`), a path (`/room/abc123`) or a bare code.
 */
export function parseRoomInput(input: string): string | null {
	const v = input.trim();
	if (!v) return null;
	const m = v.match(/(?:^|\/)room\/([A-Za-z0-9_-]{1,64})(?:[/?#]|$)/);
	if (m) return m[1];
	if (/^[A-Za-z0-9_-]{4,64}$/.test(v)) return v;
	return null;
}
