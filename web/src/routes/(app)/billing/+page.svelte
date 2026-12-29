<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { onMount } from 'svelte';
	import CreditCard from '@lucide/svelte/icons/credit-card';
	import Landmark from '@lucide/svelte/icons/landmark';
	import {
		account as accountApi,
		errorMessage,
		type Account,
		type Order,
		type Plan
	} from '#lib/api';
	import { account } from '#lib/account.svelte.ts';
	import { pendingOrder, pollOrder, returnParam } from '#lib/billing/orders.ts';
	import { isSubscriptionActive, planAction, type PlanAction } from '#lib/billing/plans.ts';
	import { notifyError } from '#lib/plan-required.ts';
	import { session } from '#lib/session.svelte.ts';
	import { site } from '#lib/site.svelte.ts';
	import { Button, ConfirmDialog, ErrorState, Modal, Skeleton, Spinner, toast } from '#lib/ui';
	import PageHeader from '#lib/components/PageHeader.svelte';
	import CurrentPlanCard from '#lib/components/billing/CurrentPlanCard.svelte';
	import OrderHistory from '#lib/components/billing/OrderHistory.svelte';
	import PendingOrderCard from '#lib/components/billing/PendingOrderCard.svelte';
	import PlanCard from '#lib/components/billing/PlanCard.svelte';
	import PlanGrid from '#lib/components/billing/PlanGrid.svelte';
	import RedeemForm from '#lib/components/billing/RedeemForm.svelte';

	const userId = $derived(session.user?.id ?? '');
	const isAdmin = $derived(session.isAdmin);
	const payments = $derived(site.info.payments);
	const plans = $derived(site.info.plans);

	let orders = $state<Order[] | null>(null);
	let ordersError = $state<string | null>(null);
	const pending = $derived(orders ? pendingOrder(orders) : null);
	const past = $derived(orders?.filter((o) => o.status !== 'pending') ?? []);

	async function loadOrders() {
		try {
			orders = await accountApi.listOrders();
			ordersError = null;
		} catch (e) {
			if (!orders) ordersError = errorMessage(e);
		}
	}

	function upsertOrder(o: Order) {
		const list = orders ?? [];
		orders = list.some((x) => x.id === o.id)
			? list.map((x) => (x.id === o.id ? o : x))
			: [o, ...list];
	}

	/** A purchase or a code changed the plan: everything that depends on it is read again. */
	async function planChanged(a?: Account) {
		if (a) account.set(a);
		await Promise.all([a ? null : account.refresh(), session.refresh(), loadOrders()]);
	}

	/* ---- returning from the card checkout (`?paid=` / `?cancelled=`) ---- */

	let returnState = $state<'none' | 'waiting' | 'paid' | 'timeout' | 'cancelled' | 'abandoned'>(
		'none'
	);
	let pollAbort: AbortController | null = null;

	async function waitForPayment(orderId: string) {
		pollAbort?.abort();
		const ctrl = (pollAbort = new AbortController());
		returnState = 'waiting';
		const outcome = await pollOrder({
			fetchOrder: async () =>
				(await accountApi.listOrders(ctrl.signal)).find((o) => o.id === orderId) ?? null,
			signal: ctrl.signal
		});
		if (outcome.kind === 'aborted') return;
		if (outcome.kind === 'paid') {
			returnState = 'paid';
			toast.success(`Payment received. You’re on ${outcome.order.planName}.`);
			await planChanged();
		} else if (outcome.kind === 'cancelled') {
			returnState = 'cancelled';
			await loadOrders();
		} else {
			returnState = 'timeout';
		}
	}

	onMount(() => {
		if (userId) void account.ensure(userId);
		void loadOrders();
		void site.reload();
		const { paid, cancelled } = returnParam(page.url);
		if (paid) void waitForPayment(paid);
		else if (cancelled) returnState = 'abandoned';
		if (paid || cancelled) {
			void goto('/billing', { replace: true, reset: false });
		}
		return () => pollAbort?.abort();
	});

	/* ---- buying ---- */

	let busyPlan = $state<string | null>(null);
	let switchOpen = $state(false);
	let switchTarget = $state<{ plan: Plan; action: PlanAction } | null>(null);
	let payOpen = $state(false);
	let payTarget = $state<Plan | null>(null);
	let pendingEl = $state<HTMLElement | null>(null);

	function actionFor(plan: Plan): PlanAction {
		return planAction(plan, { account: account.data, payments });
	}

	function select(plan: Plan, action: PlanAction) {
		if (action.disabled || busyPlan) return;
		if (action.warning) {
			switchTarget = { plan, action };
			switchOpen = true;
			return;
		}
		choosePayment(plan);
	}

	function choosePayment(plan: Plan) {
		if (plan.priceMinor > 0 && payments.stripe && payments.manual) {
			payTarget = plan;
			payOpen = true;
			return;
		}
		void buy(plan, plan.priceMinor > 0 ? (payments.stripe ? 'stripe' : 'manual') : undefined);
	}

	async function buy(plan: Plan, provider?: 'manual' | 'stripe') {
		payOpen = false;
		busyPlan = plan.id;
		try {
			const res = await accountApi.createOrder({ planId: plan.id, provider });
			if (res.checkoutUrl) {
				location.assign(res.checkoutUrl);
				return;
			}
			// Creating an order cancels an earlier pending one (HOSTED §7.2).
			if (orders) {
				orders = orders.map((o) =>
					o.status === 'pending' && o.id !== res.order.id ? { ...o, status: 'cancelled' } : o
				);
			}
			upsertOrder(res.order);
			if (res.order.status === 'paid') {
				toast.success(`You’re on ${res.order.planName}.`);
				await planChanged();
			} else {
				toast.info('Order created. Pay as described below.');
				requestAnimationFrame(() =>
					pendingEl?.scrollIntoView({ behavior: 'smooth', block: 'start' })
				);
			}
		} catch (e) {
			notifyError(e);
		} finally {
			busyPlan = null;
		}
	}

	const hasPlan = $derived(isSubscriptionActive(account.data?.subscription));
</script>

<svelte:head><title>{site.title('Plans')}</title></svelte:head>

<div class="mx-auto flex max-w-[1080px] flex-col gap-8">
	<PageHeader
		title="Plans"
		description="Each purchase covers one period. Nothing renews by itself."
	/>

	{#if returnState === 'waiting'}
		<div
			class="flex items-center gap-3 rounded-card border border-line bg-surface px-4 py-3 text-base"
			role="status"
		>
			<Spinner size={18} />
			Waiting for the payment to arrive…
		</div>
	{:else if returnState === 'timeout'}
		<div
			class="flex flex-wrap items-center gap-3 rounded-card border border-warn/40 bg-warn/10 px-4 py-3 text-base text-text"
			role="status"
		>
			<span class="min-w-0 flex-1">
				The payment hasn’t arrived yet. It can take a few minutes; your plan starts as soon as it
				does.
			</span>
			<Button size="sm" onclick={() => void loadOrders().then(() => planChanged())}>
				Check again
			</Button>
		</div>
	{:else if returnState === 'abandoned'}
		<div
			class="rounded-card border border-line bg-surface px-4 py-3 text-base text-muted"
			role="status"
		>
			Payment cancelled. Nothing was charged.
		</div>
	{:else if returnState === 'cancelled'}
		<div
			class="rounded-card border border-line bg-surface px-4 py-3 text-base text-muted"
			role="status"
		>
			That order was cancelled. Nothing was charged.
		</div>
	{/if}

	{#if pending}
		<div bind:this={pendingEl} class="scroll-mt-24">
			<PendingOrderCard
				order={pending}
				instructions={site.info.paymentInstructions ?? ''}
				contact={site.info.contact}
				onchange={upsertOrder}
			/>
		</div>
	{/if}

	{#if isAdmin}
		<section
			class="rounded-card border border-line bg-surface p-5 sm:p-6"
			aria-labelledby="admin-title"
		>
			<h2 id="admin-title" class="text-md font-semibold">You’re an administrator</h2>
			<p class="mt-1 text-base text-muted">
				No limits apply to you. The plans below are what others see.
			</p>
		</section>
	{:else if account.data}
		<CurrentPlanCard account={account.data} />
	{:else if account.error}
		<ErrorState
			title="Couldn’t load your plan"
			message={account.error}
			onRetry={() => account.refresh()}
		/>
	{:else}
		<Skeleton class="h-40" rounded="card" />
	{/if}

	<section aria-labelledby="plans-title" class="flex flex-col gap-4">
		<h2 id="plans-title" class="text-lg font-semibold">
			{hasPlan ? 'Change or renew' : 'Choose a plan'}
		</h2>
		{#if plans.length === 0}
			<p class="text-base text-muted">No plans are on offer right now.</p>
		{:else if !account.data && !isAdmin}
			<Skeleton class="h-80" rounded="card" />
		{:else}
			<PlanGrid {plans}>
				{#snippet card(plan)}
					{@const action = actionFor(plan)}
					<PlanCard
						{plan}
						{action}
						current={action.kind === 'current' || (action.kind === 'renew' && hasPlan)}
						busy={busyPlan === plan.id}
						onselect={select}
					/>
				{/snippet}
			</PlanGrid>
		{/if}
	</section>

	<section aria-labelledby="redeem-title" class="flex flex-col gap-3">
		<div>
			<h2 id="redeem-title" class="text-lg font-semibold">Have a code?</h2>
			<p class="mt-1 text-base text-muted">A code gives you a plan without paying here.</p>
		</div>
		<div class="max-w-xl">
			<RedeemForm onredeemed={(order, a) => (upsertOrder(order), void planChanged(a))} />
		</div>
	</section>

	<section aria-labelledby="orders-title" class="flex flex-col gap-3">
		<h2 id="orders-title" class="text-lg font-semibold">Orders</h2>
		{#if ordersError}
			<ErrorState title="Couldn’t load your orders" message={ordersError} onRetry={loadOrders} />
		{:else if !orders}
			<Skeleton class="h-24" rounded="card" />
		{:else if past.length === 0}
			<p class="text-base text-muted">No orders yet.</p>
		{:else}
			<OrderHistory orders={past} />
		{/if}
	</section>
</div>

<ConfirmDialog
	bind:open={switchOpen}
	danger={false}
	title="Switch to {switchTarget?.plan.name ?? ''}?"
	message={switchTarget?.action.warning ?? ''}
	confirmLabel="Switch plan"
	cancelLabel="Keep my plan"
	onConfirm={() => {
		const t = switchTarget;
		if (t) setTimeout(() => choosePayment(t.plan), 0);
	}}
/>

<Modal bind:open={payOpen} title="How would you like to pay?" size="sm">
	{#if payTarget}
		{@const plan = payTarget}
		<div class="flex flex-col gap-3">
			<Button variant="primary" icon={CreditCard} block onclick={() => buy(plan, 'stripe')}>
				Pay by card
			</Button>
			<Button icon={Landmark} block onclick={() => buy(plan, 'manual')}>Pay another way</Button>
			<p class="text-sm text-muted">
				Another way: you get the payment instructions, and the plan starts once the payment is
				confirmed.
			</p>
		</div>
	{/if}
</Modal>
