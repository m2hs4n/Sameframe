<script lang="ts">
	import Clock from '@lucide/svelte/icons/clock';
	import { account as accountApi, errorMessage, type Order } from '#lib/api';
	import { formatMoney } from '#lib/billing/price.ts';
	import { Badge, Button, ConfirmDialog, Field, Input, toast } from '#lib/ui';

	/**
	 * A pending order (PRODUCTION §7.2, §12.3): the operator's payment instructions, the amount, a
	 * reference the buyer attaches ("I have paid"), and "Cancel order". A pending card order
	 * (Stripe) only waits or can be cancelled. Instructions are plain text with line breaks.
	 */
	type Props = {
		order: Order;
		instructions: string;
		contact: string;
		onchange: (order: Order) => void;
	};
	let { order, instructions, contact, onchange }: Props = $props();

	let reference = $state('');
	let saving = $state(false);
	let error = $state<string | null>(null);
	let cancelOpen = $state(false);

	// Start from what was saved before (re-synced when another order arrives).
	let syncedFor = '';
	$effect.pre(() => {
		if (order.id !== syncedFor) {
			syncedFor = order.id;
			reference = order.reference ?? '';
		}
	});

	const manual = $derived(order.provider === 'manual');
	const saved = $derived(!!order.reference && order.reference === reference.trim());

	async function markPaid(e: SubmitEvent) {
		e.preventDefault();
		error = null;
		const ref = reference.trim();
		if (!ref) {
			error = 'Add something that identifies your payment, like a transaction number.';
			return;
		}
		if (saving) return;
		saving = true;
		try {
			onchange(await accountApi.setReference(order.id, ref));
			toast.success('Thanks. Your plan starts once the payment is confirmed.');
		} catch (err) {
			error = errorMessage(err);
		} finally {
			saving = false;
		}
	}

	async function cancel() {
		onchange(await accountApi.cancelOrder(order.id));
		toast.info('Order cancelled');
	}
</script>

<section
	aria-labelledby="pending-title"
	class="rounded-card border border-accent/40 bg-surface p-5 shadow-[0_0_0_1px_var(--accent-soft)] sm:p-6"
>
	<div class="flex flex-wrap items-start justify-between gap-3">
		<div class="min-w-0">
			<p class="flex items-center gap-1.5 text-sm font-medium text-accent">
				<Clock size={14} strokeWidth={2} aria-hidden="true" />
				{manual ? 'Waiting for your payment' : 'Card payment not finished'}
			</p>
			<h2 id="pending-title" class="mt-1 text-lg font-semibold break-words">
				{order.planName}
			</h2>
		</div>
		<div class="text-right">
			<p class="text-xl font-semibold tabular">{formatMoney(order.amountMinor, order.currency)}</p>
			{#if saved}<Badge tone="info" class="mt-1">Reference sent</Badge>{/if}
		</div>
	</div>

	{#if manual}
		<div class="mt-4 rounded-control border border-line bg-surface-2 p-4">
			<h3 class="text-sm font-medium text-text">How to pay</h3>
			{#if instructions.trim()}
				<p class="mt-2 text-base break-words whitespace-pre-wrap text-muted">{instructions}</p>
			{:else}
				<p class="mt-2 text-base text-muted">
					Pay {formatMoney(order.amountMinor, order.currency)} the way the site’s owner asked you to{contact
						? ` (${contact})`
						: ''}, then tell us how we can recognise your payment below.
				</p>
			{/if}
			<p class="mt-3 text-sm text-muted">
				Order <span class="font-mono text-text select-all">{order.id}</span> — mention it with your payment.
			</p>
		</div>

		<form class="mt-4 flex flex-col gap-3" onsubmit={markPaid} novalidate>
			<Field
				label="Payment reference"
				hint="A transaction number, the payer’s name, or anything that helps match your payment."
				{error}
			>
				{#snippet children(a)}
					<Input {...a} bind:value={reference} maxlength={200} autocomplete="off" />
				{/snippet}
			</Field>
			<div class="flex flex-col-reverse gap-2 sm:flex-row sm:justify-end">
				<Button variant="ghost" onclick={() => (cancelOpen = true)}>Cancel order</Button>
				<Button type="submit" variant="primary" loading={saving}>I have paid</Button>
			</div>
		</form>
	{:else}
		<p class="mt-3 text-base text-muted">
			The checkout was left before paying. Choose the plan again to pay, or cancel this order.
		</p>
		<div class="mt-4 flex justify-end">
			<Button variant="ghost" onclick={() => (cancelOpen = true)}>Cancel order</Button>
		</div>
	{/if}
</section>

<ConfirmDialog
	bind:open={cancelOpen}
	title="Cancel the order for “{order.planName}”?"
	message="If you already paid, keep the order and add your reference instead."
	confirmLabel="Cancel order"
	cancelLabel="Keep order"
	onConfirm={cancel}
/>
