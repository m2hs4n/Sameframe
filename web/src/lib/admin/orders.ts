/** The admin's Orders tab (PRODUCTION §12.5). Pure. */
import type { AdminOrdersQuery, Order, OrderStatus } from '../api/types';

export type OrderFilter = OrderStatus | 'all';

export function ordersQuery(filter: OrderFilter, search: string): AdminOrdersQuery {
	const q = search.trim().slice(0, 200);
	return { ...(filter === 'all' ? {} : { status: filter }), ...(q ? { q } : {}) };
}

/** After "Mark paid" / "Cancel": the row changes, or leaves a list it no longer belongs to. */
export function applyOrder(orders: Order[], next: Order, filter: OrderFilter): Order[] {
	if (filter !== 'all' && next.status !== filter) return orders.filter((o) => o.id !== next.id);
	return orders.map((o) => (o.id === next.id ? { ...next, user: next.user ?? o.user } : o));
}

/** The server lists at most this many. */
export const ORDERS_LIMIT = 200;

/** The badge on the tab: nothing, "3", "200+". */
export function pendingBadge(n: number | null): string | null {
	if (!n) return null;
	return n >= ORDERS_LIMIT ? `${ORDERS_LIMIT}+` : String(n);
}
