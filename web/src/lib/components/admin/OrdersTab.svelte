<script lang="ts">
	/** Orders (PRODUCTION §12.5): who wants what, and "Mark paid" for manual payments. */
	import Check from '@lucide/svelte/icons/check';
	import ReceiptText from '@lucide/svelte/icons/receipt-text';
	import Search from '@lucide/svelte/icons/search';
	import X from '@lucide/svelte/icons/x';
	import { admin, errorMessage, type Order } from '#lib/api';
	import {
		Badge,
		Button,
		EmptyState,
		ErrorState,
		Field,
		Input,
		Modal,
		Segmented,
		Skeleton,
		Textarea,
		Time,
		toast,
		type BadgeTone
	} from '#lib/ui';
	import { applyOrder, ORDERS_LIMIT, ordersQuery, type OrderFilter } from '#lib/admin/orders.ts';
	import { providerLabel } from '#lib/billing/orders.ts';
	import { formatDuration, formatMoney } from '#lib/billing/price.ts';

	type Props = {
		/** The tab is showing: poll. */
		active: boolean;
		/** Something changed: the pending badge is read again. */
		onchange: () => void;
	};
	let { active, onchange }: Props = $props();

	const POLL_MS = 30_000;
	const SEARCH_MS = 300;

	let orders = $state<Order[] | null>(null);
	let loadError = $state<string | null>(null);
	let filter = $state<OrderFilter>('all');
	let search = $state('');
	let ctl: AbortController | null = null;

	async function load(silent = false) {
		ctl?.abort();
		const c = (ctl = new AbortController());
		if (!silent) loadError = null;
		try {
			const list = await admin.listAllOrders(ordersQuery(filter, search), c.signal);
			if (c.signal.aborted) return;
			orders = list;
			loadError = null;
		} catch (e) {
			// A failed background refresh keeps the list.
			if (!c.signal.aborted && !(silent && orders)) loadError = errorMessage(e);
		}
	}

	// Filter and (debounced) search; the first run loads at once.
	let first = true;
	$effect(() => {
		void filter;
		const typed = search;
		const t = setTimeout(() => void load(), first || !typed ? 0 : SEARCH_MS);
		first = false;
		return () => clearTimeout(t);
	});
	$effect(() => () => ctl?.abort());

	// No server events exist for orders.
	$effect(() => {
		if (!active) return;
		const id = setInterval(() => {
			if (document.hidden) return;
			void load(true);
			onchange();
		}, POLL_MS);
		return () => clearInterval(id);
	});

	const FILTERS = [
		{ value: 'all' as const, label: 'All' },
		{ value: 'pending' as const, label: 'Pending' },
		{ value: 'paid' as const, label: 'Paid' },
		{ value: 'cancelled' as const, label: 'Cancelled' }
	];
	const STATUS: Record<Order['status'], { label: string; tone: BadgeTone }> = {
		pending: { label: 'Pending', tone: 'warn' },
		paid: { label: 'Paid', tone: 'ok' },
		cancelled: { label: 'Cancelled', tone: 'neutral' }
	};
	const EMPTY: Record<OrderFilter, string> = {
		all: 'No orders yet.',
		pending: 'No orders are waiting.',
		paid: 'No paid orders yet.',
		cancelled: 'No cancelled orders.'
	};

	const amount = (o: Order) =>
		o.amountMinor > 0 ? formatMoney(o.amountMinor, o.currency) : 'No charge';
	const buyer = (o: Order) => o.user?.name ?? 'Deleted account';

	/* ---- mark paid / cancel ---- */

	let actionOpen = $state(false);
	let action = $state<{ kind: 'paid' | 'cancel'; order: Order } | null>(null);
	let note = $state('');
	let busy = $state(false);
	let actionError = $state<string | null>(null);

	function ask(kind: 'paid' | 'cancel', order: Order) {
		action = { kind, order };
		note = order.note ?? '';
		actionError = null;
		actionOpen = true;
	}

	async function run(e: SubmitEvent) {
		e.preventDefault();
		if (!action || busy) return;
		busy = true;
		actionError = null;
		const { kind, order } = action;
		try {
			const text = note.trim();
			const next =
				kind === 'paid'
					? await admin.markOrderPaid(order.id, text)
					: await admin.cancelOrder(order.id, text);
			if (orders) orders = applyOrder(orders, next, filter);
			toast.success(
				kind === 'paid' ? `${buyer(order)} is on ${order.planName} now` : 'Order cancelled'
			);
			actionOpen = false;
			onchange();
		} catch (e) {
			actionError = errorMessage(e);
			void load(true);
		} finally {
			busy = false;
		}
	}
</script>

<div class="flex flex-col gap-4">
	<div class="flex flex-col gap-3 sm:flex-row sm:items-center">
		<Input
			bind:value={search}
			icon={Search}
			type="search"
			placeholder="Name, e-mail, reference or order"
			aria-label="Search orders"
			autocomplete="off"
			class="min-w-0 sm:max-w-xs sm:flex-1"
		/>
		<Segmented label="Status" options={FILTERS} bind:value={filter} class="max-sm:w-full" />
	</div>

	{#if loadError}
		<ErrorState title="Couldn’t load the orders" message={loadError} onRetry={() => load()} />
	{:else if !orders}
		<div class="flex flex-col gap-2" aria-busy="true" aria-label="Loading orders">
			{#each [0, 1, 2, 3] as i (i)}
				<div class="flex items-center gap-4 rounded-card border border-line bg-surface p-4">
					<Skeleton class="h-4 w-36" /><Skeleton class="h-4 w-24" />
					<div class="flex-1"></div>
					<Skeleton class="h-8 w-24" rounded="control" />
				</div>
			{/each}
		</div>
	{:else if orders.length === 0}
		<EmptyState
			icon={ReceiptText}
			compact={!!search.trim()}
			title={search.trim() ? `No order matches “${search.trim()}”.` : EMPTY[filter]}
		/>
	{:else}
		<div class="hidden overflow-x-auto rounded-card border border-line bg-surface lg:block">
			<table class="w-full text-left text-base">
				<thead class="border-b border-line text-sm text-muted">
					<tr>
						{#each ['Buyer', 'Plan', 'Amount', 'Payment', 'Created', 'Status'] as h (h)}
							<th scope="col" class="px-3 py-2.5 font-medium first:pl-4">{h}</th>
						{/each}
						<th scope="col" class="px-3"><span class="sr-only">Actions</span></th>
					</tr>
				</thead>
				<tbody class="divide-y divide-line">
					{#each orders as o (o.id)}
						<tr class="align-top transition-colors duration-150 hover:bg-surface-2/50">
							<th scope="row" class="max-w-56 px-3 py-3 pl-4 font-normal">
								<p class="truncate font-medium">{buyer(o)}</p>
								{#if o.user}
									<p class="truncate text-sm text-muted">{o.user.email ?? `@${o.user.username}`}</p>
								{/if}
							</th>
							<td class="max-w-44 px-3 py-3">
								<p class="truncate">{o.planName}</p>
								<p class="text-sm text-muted">{formatDuration(o.periodDays)}</p>
							</td>
							<td class="px-3 py-3 whitespace-nowrap tabular">{amount(o)}</td>
							<td class="max-w-64 px-3 py-3">
								<p>{providerLabel(o.provider)}</p>
								{@render details(o)}
							</td>
							<td class="px-3 py-3 whitespace-nowrap text-muted"><Time ts={o.createdAt} /></td>
							<td class="px-3 py-3">
								<Badge tone={STATUS[o.status].tone}>{STATUS[o.status].label}</Badge>
							</td>
							<td class="px-3 py-2.5">{@render actions(o)}</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>

		<ul class="flex flex-col gap-3 lg:hidden">
			{#each orders as o (o.id)}
				<li class="flex flex-col gap-3 rounded-card border border-line bg-surface p-4">
					<div class="flex items-start justify-between gap-3">
						<div class="min-w-0">
							<p class="truncate font-medium">{buyer(o)}</p>
							{#if o.user}
								<p class="truncate text-sm text-muted">{o.user.email ?? `@${o.user.username}`}</p>
							{/if}
						</div>
						<Badge tone={STATUS[o.status].tone}>{STATUS[o.status].label}</Badge>
					</div>
					<div class="flex items-baseline justify-between gap-3">
						<p class="min-w-0 truncate">{o.planName} · {formatDuration(o.periodDays)}</p>
						<p class="shrink-0 font-medium tabular">{amount(o)}</p>
					</div>
					<div class="text-sm">
						<p class="text-muted">{providerLabel(o.provider)} · <Time ts={o.createdAt} /></p>
						{@render details(o)}
					</div>
					{@render actions(o)}
				</li>
			{/each}
		</ul>
		{#if orders.length >= ORDERS_LIMIT}
			<p class="text-sm text-muted">
				The newest {ORDERS_LIMIT} orders are shown. Search to find older ones.
			</p>
		{/if}
	{/if}
</div>

{#snippet details(o: Order)}
	{#if o.reference}
		<p class="text-sm break-words text-muted">
			<span class="sr-only">Reference:</span>
			<span class="font-mono text-[13px]">{o.reference}</span>
		</p>
	{/if}
	{#if o.note}<p class="text-sm break-words text-muted">Note: {o.note}</p>{/if}
{/snippet}

{#snippet actions(o: Order)}
	{#if o.status === 'pending'}
		<div class="flex gap-2 lg:justify-end">
			<Button
				size="sm"
				variant="primary"
				icon={Check}
				class="max-lg:flex-1"
				aria-label="Mark the order of {buyer(o)} paid"
				onclick={() => ask('paid', o)}
			>
				Mark paid
			</Button>
			<Button
				size="sm"
				variant="ghost"
				icon={X}
				aria-label="Cancel the order of {buyer(o)}"
				onclick={() => ask('cancel', o)}
			>
				Cancel
			</Button>
		</div>
	{/if}
{/snippet}

<Modal
	bind:open={actionOpen}
	title={action?.kind === 'cancel' ? 'Cancel this order?' : 'Mark this order paid?'}
	size="sm"
>
	{#if action}
		{@const o = action.order}
		<form id="order-form" class="flex flex-col gap-4" onsubmit={run}>
			<div class="rounded-control bg-surface-2 px-3 py-2.5">
				<p class="font-medium break-words">{buyer(o)}</p>
				<p class="text-base text-muted">{o.planName} · {amount(o)}</p>
				{@render details(o)}
			</div>
			<p class="text-base text-muted">
				{action.kind === 'paid'
					? 'Their plan starts right away. This can’t be undone here; you can change it under Users.'
					: 'Nothing is refunded by this. They can order again at any time.'}
				{#if action.kind === 'paid' && o.provider === 'stripe'}
					Card payments mark themselves paid; do this only if you checked it in Stripe.
				{/if}
			</p>
			<Field label="Note (optional)" hint="Only admins see it.">
				{#snippet children(a)}
					<Textarea {...a} bind:value={note} rows={2} maxlength={500} />
				{/snippet}
			</Field>
			{#if actionError}<p class="text-sm text-danger" role="alert">{actionError}</p>{/if}
		</form>
	{/if}
	{#snippet footer()}
		<Button variant="ghost" onclick={() => (actionOpen = false)}>Back</Button>
		<Button
			type="submit"
			form="order-form"
			variant={action?.kind === 'cancel' ? 'danger' : 'primary'}
			loading={busy}
		>
			{action?.kind === 'cancel' ? 'Cancel order' : 'Mark paid'}
		</Button>
	{/snippet}
</Modal>
