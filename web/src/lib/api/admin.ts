import { api, seg } from './client';
import type {
	AdminOrdersQuery,
	AdminStats,
	AdminUser,
	CreateInviteBody,
	CreateUserBody,
	CreateVouchersBody,
	Invite,
	Order,
	OrderResponse,
	OrdersList,
	Plan,
	PlanBody,
	PlanResponse,
	PlansList,
	SetSubscriptionBody,
	SiteSettings,
	SiteSettingsPatch,
	SiteSettingsResponse,
	UpdateUserBody,
	Voucher,
	VouchersList
} from './types';

/** GET /admin/users */
export async function listUsers(signal?: AbortSignal): Promise<AdminUser[]> {
	return (await api.get<{ users: AdminUser[] }>('/admin/users', { signal })).users;
}

/** POST /admin/users → 201 */
export async function createUser(body: CreateUserBody): Promise<AdminUser> {
	return (await api.post<{ user: AdminUser }>('/admin/users', body)).user;
}

/** PATCH /admin/users/:id */
export async function updateUser(id: string, body: UpdateUserBody): Promise<AdminUser> {
	return (await api.patch<{ user: AdminUser }>(`/admin/users/${seg(id)}`, body)).user;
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

/* Production edition (PRODUCTION §10.4). Users in admin responses are `AdminUser` there. */

/** GET /admin/site (both modes) */
export async function getSiteSettings(signal?: AbortSignal): Promise<SiteSettings> {
	return (await api.get<SiteSettingsResponse>('/admin/site', { signal })).settings;
}

/** PATCH /admin/site — merges; `400` names the field. */
export async function updateSiteSettings(body: SiteSettingsPatch): Promise<SiteSettings> {
	return (await api.patch<SiteSettingsResponse>('/admin/site', body)).settings;
}

/** GET /admin/plans — all plans, with `subscribers`. */
export async function listPlans(signal?: AbortSignal): Promise<Plan[]> {
	return (await api.get<PlansList>('/admin/plans', { signal })).plans;
}

/** POST /admin/plans → 201 */
export async function createPlan(body: PlanBody): Promise<Plan> {
	return (await api.post<PlanResponse>('/admin/plans', body)).plan;
}

/** PATCH /admin/plans/:id */
export async function updatePlan(id: string, body: Partial<PlanBody>): Promise<Plan> {
	return (await api.patch<PlanResponse>(`/admin/plans/${seg(id)}`, body)).plan;
}

/** DELETE /admin/plans/:id → 204; `409` while it has active subscribers. */
export const deletePlan = (id: string) => api.del(`/admin/plans/${seg(id)}`);

/** GET /admin/orders?status=&q= — newest first, at most 200, with `user`. */
export async function listAllOrders(
	query: AdminOrdersQuery = {},
	signal?: AbortSignal
): Promise<Order[]> {
	return (await api.get<OrdersList>('/admin/orders', { query, signal })).orders;
}

/** POST /admin/orders/:id/paid */
export async function markOrderPaid(id: string, note?: string): Promise<Order> {
	return (await api.post<OrderResponse>(`/admin/orders/${seg(id)}/paid`, note ? { note } : {}))
		.order;
}

/** POST /admin/orders/:id/cancel — pending only. */
export async function cancelOrder(id: string, note?: string): Promise<Order> {
	return (await api.post<OrderResponse>(`/admin/orders/${seg(id)}/cancel`, note ? { note } : {}))
		.order;
}

/** GET /admin/vouchers — newest first. */
export async function listVouchers(signal?: AbortSignal): Promise<Voucher[]> {
	return (await api.get<VouchersList>('/admin/vouchers', { signal })).vouchers;
}

/** POST /admin/vouchers → 201, the new codes. */
export async function createVouchers(body: CreateVouchersBody): Promise<Voucher[]> {
	return (await api.post<VouchersList>('/admin/vouchers', body)).vouchers;
}

/** DELETE /admin/vouchers/:code → 204 */
export const deleteVoucher = (code: string) => api.del(`/admin/vouchers/${seg(code)}`);

/** POST /admin/users/:id/subscription — grant a plan (or `planId: null` to end it now). */
export async function setSubscription(id: string, body: SetSubscriptionBody): Promise<AdminUser> {
	return (await api.post<{ user: AdminUser }>(`/admin/users/${seg(id)}/subscription`, body)).user;
}
