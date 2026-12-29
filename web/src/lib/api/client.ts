import type { ErrorCode } from './types';

export const API_BASE = '/api';

/** A failed API call. `message` is safe to show to the user (PROTOCOL.md conventions). */
export class ApiError extends Error {
	readonly status: number;
	readonly code: ErrorCode | 'network' | 'aborted';
	readonly headers: Headers | null;
	/** The field the server blamed (`error.field`), when it named one. */
	readonly field: string | null;

	constructor(
		status: number,
		code: ApiError['code'],
		message: string,
		headers: Headers | null = null,
		field: string | null = null
	) {
		super(message);
		this.name = 'ApiError';
		this.status = status;
		this.code = code;
		this.headers = headers;
		this.field = field;
	}
}

export function isApiError(e: unknown): e is ApiError {
	return e instanceof ApiError;
}

/** A user-facing message for anything thrown by an API call. */
export function errorMessage(e: unknown, fallback = 'Something went wrong. Please try again.') {
	if (e instanceof ApiError) return e.message || fallback;
	return fallback;
}

const STATUS_CODES: Record<number, ErrorCode> = {
	400: 'bad_request',
	401: 'unauthorized',
	402: 'plan_required',
	403: 'forbidden',
	404: 'not_found',
	409: 'conflict',
	413: 'too_large',
	415: 'unsupported_media',
	429: 'rate_limited',
	502: 'bad_gateway'
};

const FALLBACK_MESSAGES: Partial<Record<ApiError['code'], string>> = {
	unauthorized: 'Please sign in again.',
	forbidden: 'You are not allowed to do that.',
	not_found: 'That no longer exists.',
	rate_limited: 'Too many attempts. Wait a moment and try again.',
	too_large: 'That is too large.',
	plan_required: 'This needs a plan.',
	quota_exceeded: 'There is not enough room left in your storage.',
	limit_reached: 'Your plan’s limit is reached.',
	room_full: 'This room is full.',
	signup_closed: 'Sign-up is closed.',
	bad_gateway: 'The payment provider did not answer. Try again.',
	internal: 'The server ran into a problem. Please try again.',
	network: 'Can’t reach the server. Check your connection and try again.'
};

/* --------------------------------------------------------------------------------------- */
/* 401 handling: the session module registers a handler (avoids an import cycle).          */
/* --------------------------------------------------------------------------------------- */

let unauthorizedHandler: (() => void) | null = null;

export function setUnauthorizedHandler(fn: (() => void) | null) {
	unauthorizedHandler = fn;
}

export type Query = Record<string, string | number | boolean | null | undefined>;

export type RequestOptions = {
	body?: unknown;
	query?: Query;
	signal?: AbortSignal;
	/**
	 * When false a 401 does not trigger the global "go to sign in" redirect
	 * (used by /auth/login, /auth/me, invites, register).
	 */
	auth?: boolean;
	headers?: Record<string, string>;
};

export function buildUrl(path: string, query?: Query): string {
	let url = API_BASE + path;
	if (query) {
		const params = new URLSearchParams();
		for (const [k, v] of Object.entries(query)) {
			if (v === undefined || v === null) continue;
			params.set(k, String(v));
		}
		const qs = params.toString();
		if (qs) url += (url.includes('?') ? '&' : '?') + qs;
	}
	return url;
}

export async function toApiError(res: Response): Promise<ApiError> {
	let code: ApiError['code'] = STATUS_CODES[res.status] ?? 'internal';
	let message = '';
	let field: string | null = null;
	try {
		const body = (await res.json()) as {
			error?: { code?: ErrorCode; message?: string; field?: unknown };
		};
		if (body?.error?.code) code = body.error.code;
		if (body?.error?.message) message = body.error.message;
		if (typeof body?.error?.field === 'string' && body.error.field) field = body.error.field;
	} catch {
		/* non-JSON error body */
	}
	return new ApiError(
		res.status,
		code,
		message || FALLBACK_MESSAGES[code] || `Request failed (${res.status}).`,
		res.headers,
		field
	);
}

/**
 * Typed JSON request against `/api`. Resolves with the parsed body (or `undefined` for 204).
 * Throws `ApiError` for non-2xx responses and network failures.
 */
export async function request<T>(
	method: 'GET' | 'POST' | 'PATCH' | 'PUT' | 'DELETE',
	path: string,
	opts: RequestOptions = {}
): Promise<T> {
	const headers: Record<string, string> = { Accept: 'application/json', ...opts.headers };
	let body: BodyInit | undefined;
	if (opts.body !== undefined) {
		headers['Content-Type'] = 'application/json';
		body = JSON.stringify(opts.body);
	}

	let res: Response;
	try {
		res = await fetch(buildUrl(path, opts.query), {
			method,
			headers,
			body,
			credentials: 'same-origin',
			signal: opts.signal
		});
	} catch (e) {
		if (e instanceof DOMException && e.name === 'AbortError') {
			throw new ApiError(0, 'aborted', 'Request was cancelled.');
		}
		throw new ApiError(0, 'network', FALLBACK_MESSAGES.network!);
	}

	if (!res.ok) {
		const err = await toApiError(res);
		if (res.status === 401 && opts.auth !== false) unauthorizedHandler?.();
		throw err;
	}

	if (res.status === 204) return undefined as T;
	const text = await res.text();
	return (text ? JSON.parse(text) : undefined) as T;
}

export const api = {
	get: <T>(path: string, opts?: Omit<RequestOptions, 'body'>) => request<T>('GET', path, opts),
	post: <T>(path: string, body?: unknown, opts?: RequestOptions) =>
		request<T>('POST', path, { ...opts, body }),
	patch: <T>(path: string, body?: unknown, opts?: RequestOptions) =>
		request<T>('PATCH', path, { ...opts, body }),
	put: <T>(path: string, body?: unknown, opts?: RequestOptions) =>
		request<T>('PUT', path, { ...opts, body }),
	del: <T = void>(path: string, opts?: RequestOptions) => request<T>('DELETE', path, opts)
};

/** Encodes one path segment (ids are opaque strings). */
export const seg = (s: string) => encodeURIComponent(s);
