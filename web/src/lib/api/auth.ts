import { api } from './client';
import type {
	ChangePasswordBody,
	Health,
	InviteCheck,
	Meta,
	LoginBody,
	RegisterBody,
	SignupBody,
	UpdateMeBody,
	User,
	UserResponse
} from './types';
import { seg } from './client';

/** GET /health (public) */
export const health = () => api.get<Health>('/health', { auth: false });

/** GET /meta (public): version and the server's password minimum. */
export const meta = (signal?: AbortSignal) => api.get<Meta>('/meta', { auth: false, signal });

/** POST /auth/login → user + session cookie. Wrong credentials → 401, too many → 429. */
export async function login(body: LoginBody): Promise<User> {
	return (await api.post<UserResponse>('/auth/login', body, { auth: false })).user;
}

/** POST /auth/logout → 204, clears the cookie. */
export const logout = () => api.post<void>('/auth/logout', undefined, { auth: false });

/** GET /auth/me. Throws ApiError(401) when signed out (no global redirect). */
export async function me(signal?: AbortSignal): Promise<User> {
	return (await api.get<UserResponse>('/auth/me', { auth: false, signal })).user;
}

/** PATCH /auth/me */
export async function updateMe(body: UpdateMeBody): Promise<User> {
	return (await api.patch<UserResponse>('/auth/me', body)).user;
}

/** POST /auth/password → 204. All other sessions of the user are revoked. */
export const changePassword = (body: ChangePasswordBody) => api.post<void>('/auth/password', body);

/** GET /invites/:code (public) */
export async function checkInvite(code: string): Promise<boolean> {
	return (await api.get<InviteCheck>(`/invites/${seg(code)}`, { auth: false })).valid;
}

/** POST /auth/register (public; needs a valid invite) → user + session cookie. */
export async function register(body: RegisterBody): Promise<User> {
	return (await api.post<UserResponse>('/auth/register', body, { auth: false })).user;
}

/**
 * POST /auth/signup (production only) → user + session cookie, 201.
 * `403 signup_closed`; `409` when the username or the address is taken; `429`.
 */
export async function signup(body: SignupBody): Promise<User> {
	return (await api.post<UserResponse>('/auth/signup', body, { auth: false })).user;
}
