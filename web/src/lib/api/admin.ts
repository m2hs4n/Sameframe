import { api, seg } from './client';
import type {
	AdminStats,
	CreateInviteBody,
	CreateUserBody,
	Invite,
	UpdateUserBody,
	User
} from './types';

/** GET /admin/users */
export async function listUsers(signal?: AbortSignal): Promise<User[]> {
	return (await api.get<{ users: User[] }>('/admin/users', { signal })).users;
}

/** POST /admin/users → 201 */
export async function createUser(body: CreateUserBody): Promise<User> {
	return (await api.post<{ user: User }>('/admin/users', body)).user;
}

/** PATCH /admin/users/:id */
export async function updateUser(id: string, body: UpdateUserBody): Promise<User> {
	return (await api.patch<{ user: User }>(`/admin/users/${seg(id)}`, body)).user;
}

/** DELETE /admin/users/:id → 204 */
export const deleteUser = (id: string) => api.del(`/admin/users/${seg(id)}`);

/** GET /admin/invites */
export async function listInvites(signal?: AbortSignal): Promise<Invite[]> {
	return (await api.get<{ invites: Invite[] }>('/admin/invites', { signal })).invites;
}

/** POST /admin/invites → 201 */
export async function createInvite(body: CreateInviteBody): Promise<Invite> {
	return (await api.post<{ invite: Invite }>('/admin/invites', body)).invite;
}

/** DELETE /admin/invites/:code → 204 */
export const revokeInvite = (code: string) => api.del(`/admin/invites/${seg(code)}`);

/** GET /admin/stats */
export const stats = (signal?: AbortSignal) => api.get<AdminStats>('/admin/stats', { signal });

/** The link the UI shows for an invite: `{origin}/invite/{code}`. */
export const inviteLink = (code: string, origin = location.origin) =>
	`${origin}/invite/${encodeURIComponent(code)}`;
