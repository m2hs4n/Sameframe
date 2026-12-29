/**
 * After a card payment the buyer returns to `/billing?paid={orderId}` before the payment has
 * necessarily arrived: only the provider's webhook marks the order paid (PRODUCTION §7.4). The page
 * polls the order for up to a minute.
 */
import type { Order, OrderProvider } from '../api/types';

export type PollOutcome =
	| { kind: 'paid'; order: Order }
	| { kind: 'cancelled'; order: Order }
	/** still pending after the time limit (or the order was not found) */
	| { kind: 'timeout'; order: Order | null }
	| { kind: 'aborted' };

export type PollOptions = {
	/** Returns the order, or null when it is not (or no longer) in the list. */
	fetchOrder: () => Promise<Order | null>;
	intervalMs?: number;
	timeoutMs?: number;
	signal?: AbortSignal;
	/** Injected for tests. */
	sleep?: (ms: number, signal?: AbortSignal) => Promise<void>;
	now?: () => number;
};

const defaultSleep = (ms: number, signal?: AbortSignal) =>
	new Promise<void>((resolve) => {
		const t = setTimeout(resolve, ms);
		signal?.addEventListener(
			'abort',
			() => {
				clearTimeout(t);
				resolve();
			},
			{ once: true }
		);
	});

/**
 * Asks for the order every `intervalMs` (default 2 s) until it is paid or cancelled, for at most
 * `timeoutMs` (default 60 s). A failed request counts as "not yet" and is retried.
 */
export async function pollOrder(opts: PollOptions): Promise<PollOutcome> {
	const interval = opts.intervalMs ?? 2000;
	const timeout = opts.timeoutMs ?? 60_000;
	const sleep = opts.sleep ?? defaultSleep;
	const now = opts.now ?? Date.now;
	const start = now();
	let last: Order | null = null;

	for (;;) {
		if (opts.signal?.aborted) return { kind: 'aborted' };
		try {
			const order = await opts.fetchOrder();
			if (order) {
				last = order;
				if (order.status === 'paid') return { kind: 'paid', order };
				if (order.status === 'cancelled') return { kind: 'cancelled', order };
			}
		} catch {
			/* network hiccup: try again on the next tick */
		}
		if (opts.signal?.aborted) return { kind: 'aborted' };
		if (now() - start + interval > timeout) return { kind: 'timeout', order: last };
		await sleep(interval, opts.signal);
	}
}

/** The newest pending order, if any (a user has at most one; PRODUCTION §7.2). */
export function pendingOrder(orders: Order[]): Order | null {
	return orders.find((o) => o.status === 'pending') ?? null;
}

const PROVIDERS: Record<OrderProvider, string> = {
	free: 'Free',
	manual: 'Manual payment',
	voucher: 'Code',
	stripe: 'Card',
	admin: 'Granted'
};

export function providerLabel(p: OrderProvider): string {
	return PROVIDERS[p] ?? p;
}

/** The order id from `?paid=` / `?cancelled=` (opaque ids; anything odd is ignored). */
export function returnParam(url: { searchParams: { get(name: string): string | null } }): {
	paid: string | null;
	cancelled: string | null;
} {
	const ok = (v: string | null) => (v && /^[A-Za-z0-9_-]{1,64}$/.test(v) ? v : null);
	return {
		paid: ok(url.searchParams.get('paid')),
		cancelled: ok(url.searchParams.get('cancelled'))
	};
}
