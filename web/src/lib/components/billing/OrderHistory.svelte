<script lang="ts">
	import type { Order } from '#lib/api';
	import { formatMoney } from '#lib/billing/price.ts';
	import { providerLabel } from '#lib/billing/orders.ts';
	import { Badge, Time, type BadgeTone } from '#lib/ui';

	/** Past orders as a compact list (PRODUCTION §12.3). */
	let { orders }: { orders: Order[] } = $props();

	const TONE: Record<Order['status'], BadgeTone> = {
		paid: 'ok',
		pending: 'accent',
		cancelled: 'neutral'
	};
	const STATUS: Record<Order['status'], string> = {
		paid: 'Paid',
		pending: 'Pending',
		cancelled: 'Cancelled'
	};
</script>

<ul class="divide-y divide-line rounded-card border border-line bg-surface">
	{#each orders as o (o.id)}
		<li class="flex flex-wrap items-center gap-x-4 gap-y-1 px-4 py-3">
			<div class="min-w-0 flex-1">
				<p class="truncate text-base font-medium text-text">{o.planName}</p>
				<p class="text-sm text-muted">
					<Time ts={o.paidAt ?? o.createdAt} /> · {providerLabel(o.provider)}
				</p>
			</div>
			<span class="text-base text-text tabular">
				{o.amountMinor > 0 ? formatMoney(o.amountMinor, o.currency) : 'No charge'}
			</span>
			<Badge tone={TONE[o.status]}>{STATUS[o.status]}</Badge>
		</li>
	{/each}
</ul>
