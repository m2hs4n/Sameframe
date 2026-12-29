/** Which form field a refused save is about (PRODUCTION §10.4: `400` answers name the field). */
import { ApiError, errorMessage } from '../api/client';

export type FieldError = { field: string | null; message: string };

const sentence = (s: string) => (s ? s[0].toUpperCase() + s.slice(1) : s);

/**
 * `error.field` when the server sends it, else the "siteName: 1–40 characters." prefix of the
 * message, which is then taken off (the message is shown next to the field).
 */
export function fieldError(e: unknown): FieldError {
	const message = errorMessage(e);
	if (!(e instanceof ApiError)) return { field: null, message };
	const m = /^([a-z][A-Za-z]*(?:\.[a-z][A-Za-z]*)*): (.+)$/s.exec(message);
	const field = e.field ?? m?.[1] ?? null;
	return { field, message: m && m[1] === field ? sentence(m[2]) : message };
}

/** A whole number typed into a field, or null. */
export function parseWhole(text: string | number | null | undefined): number | null {
	const t = String(text ?? '').trim();
	return /^\d{1,9}$/.test(t) ? Number(t) : null;
}

/** An error text when `text` is not a whole number in the range. */
export function checkWhole(text: string | number, min: number, max: number): string | null {
	const n = parseWhole(text);
	return n === null || n < min || n > max
		? `Enter a whole number from ${min} to ${max.toLocaleString('en')}.`
		: null;
}
