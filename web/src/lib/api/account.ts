import { api, seg } from './client';
import type {
	Account,
	CreatedOrder,
	CreateOrderBody,
	DemoResult,
	GuestJoin,
	GuestLookup,
	Order,
	OrderResponse,
	OrdersList,
	RedeemResult
} from './types';

/* PRODUCTION §10.2 and §10.3: account, billing, demo and guest links. */

/** GET /account — plan, limits and usage (both modes; private: no plan, no limits). */
export const getAccount = (signal?: AbortSignal) => api.get<Account>('/account', { signal });

/** POST /account/delete → 204, cookie cleared. Wrong password → 400 `wrong_password`. */
export const deleteAccount = (password: string) => api.post<void>('/account/delete', { password });

/** GET /billing/orders — own orders, newest first, at most 50. */
export async function listOrders(signal?: AbortSignal): Promise<Order[]> {
	return (await api.get<OrdersList>('/billing/orders', { signal })).orders;
}

/** GET /billing/orders/:id — one own order (polled after a card payment). */
export async function getOrder(id: string, signal?: AbortSignal): Promise<Order> {
	return (await api.get<OrderResponse>(`/billing/orders/${seg(id)}`, { signal })).order;
}

/**
 * POST /billing/orders → `{ order, checkoutUrl? }`. Free plans come back already `paid`;
 * manual ones `pending`; Stripe ones with the Checkout URL to send the buyer to.
 */
export const createOrder = (body: CreateOrderBody) =>
	api.post<CreatedOrder>('/billing/orders', body);

/** PATCH /billing/orders/:id — the reference of an own pending manual order. */
export async function setReference(id: string, reference: string): Promise<Order> {
	return (await api.patch<OrderResponse>(`/billing/orders/${seg(id)}`, { reference })).order;
}

/** POST /billing/orders/:id/cancel — an own pending order. */
export async function cancelOrder(id: string): Promise<Order> {
	return (await api.post<OrderResponse>(`/billing/orders/${seg(id)}/cancel`)).order;
}

/** POST /billing/redeem — a voucher code (dashes and case don't matter). */
export const redeem = (code: string) => api.post<RedeemResult>('/billing/redeem', { code });

/** POST /demo → the caller's demo room, created when needed; 404 when no demo is set. */
export async function openDemo(): Promise<string> {
	return (await api.post<DemoResult>('/demo')).roomId;
}

/** GET /guest/:token (public) → the room behind a public link; 404 when the link is dead. */
export const lookupGuestLink = (token: string, signal?: AbortSignal) =>
	api.get<GuestLookup>(`/guest/${seg(token)}`, { auth: false, signal });

/**
 * POST /guest/:token (public) → a guest session for the room (201), or, for a signed-in
 * account, that account and the room id. `403 room_full`, `429`.
 */
export const joinAsGuest = (token: string, displayName: string) =>
	api.post<GuestJoin>(`/guest/${seg(token)}`, { displayName }, { auth: false });
