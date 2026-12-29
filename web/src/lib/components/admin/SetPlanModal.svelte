<script lang="ts">
	/** "Set plan…" on a user (PRODUCTION §7.5): grants a plan as given, or ends it now. */
	import { admin, errorMessage, type AdminUser, type Plan } from '#lib/api';
	import { Button, Field, Input, Modal, Segmented, Select, Skeleton, toast } from '#lib/ui';
	import {
		grantBody,
		grantError,
		planCell,
		toDateInput,
		type GrantForm
	} from '#lib/admin/grant.ts';
	import { formatDuration } from '#lib/billing/price.ts';

	type Props = { open?: boolean; user: AdminUser | null; onsaved: (user: AdminUser) => void };
	let { open = $bindable(false), user, onsaved }: Props = $props();

	let plans = $state<Plan[] | null>(null);
	let form = $state<GrantForm>({ planId: '', end: 'period', date: '' });
	let touched = $state(false);
	let busy = $state(false);
	let error = $state<string | null>(null);

	const current = $derived(planCell(user?.subscription));

	async function load(u: AdminUser) {
		plans = null;
		error = null;
		try {
			const list = await admin.listPlans();
			plans = list;
			const held = u.subscription?.planId;
			form = {
				planId: list.some((p) => p.id === held) ? held! : (list[0]?.id ?? ''),
				end: 'period',
				date: toDateInput(Date.now() + 30 * 86_400_000)
			};
		} catch (e) {
			plans = [];
			error = errorMessage(e);
		}
	}
	$effect(() => {
		if (!open || !user) return;
		touched = false;
		void load(user);
	});

	const chosen = $derived(plans?.find((p) => p.id === form.planId) ?? null);
	const dateError = $derived(grantError(form));

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		touched = true;
		if (!user || busy || dateError) return;
		busy = true;
		error = null;
		try {
			const saved = await admin.setSubscription(user.id, grantBody(form));
			toast.success(
				form.planId
					? `${user.displayName} is on ${chosen?.name ?? 'the plan'} now`
					: `${user.displayName} has no plan now`
			);
			onsaved(saved);
			open = false;
		} catch (e) {
			error = errorMessage(e);
		} finally {
			busy = false;
		}
	}
</script>

<Modal bind:open title="Set the plan of {user?.displayName ?? ''}" size="md">
	<form id="grant-form" class="flex flex-col gap-4" onsubmit={submit} novalidate>
		<p class="text-base text-muted">
			{current ? `Now: ${current.name}, ${current.detail}.` : 'Now: no plan.'}
			What you set here replaces it, without payment.
		</p>
		{#if !plans}
			<Skeleton class="h-10 w-full" rounded="control" />
		{:else}
			<Field label="Plan">
				{#snippet children(a)}
					<Select
						{...a}
						bind:value={form.planId}
						options={[
							...plans!.map((p) => ({
								value: p.id,
								label: p.visible ? p.name : `${p.name} (hidden)`
							})),
							{ value: '', label: 'No plan' }
						]}
					/>
				{/snippet}
			</Field>
			{#if form.planId}
				<div class="flex flex-col gap-2">
					<p class="text-sm font-medium">Ends</p>
					<Segmented
						label="Ends"
						block
						bind:value={form.end}
						options={[
							{ value: 'period', label: 'Plan’s period' },
							{ value: 'date', label: 'On a date' },
							{ value: 'never', label: 'Never' }
						]}
					/>
					{#if form.end === 'date'}
						<Field label="Last day" error={touched ? dateError : null}>
							{#snippet children(a)}
								<Input {...a} type="date" bind:value={form.date} min={toDateInput(Date.now())} />
							{/snippet}
						</Field>
					{:else}
						<p class="text-sm text-muted">
							{form.end === 'never' || chosen?.periodDays === 0
								? 'The plan has no end.'
								: `${formatDuration(chosen?.periodDays ?? 0)} from now.`}
						</p>
					{/if}
				</div>
			{:else}
				<p class="text-sm text-muted">
					The plan ends now: their rooms are paused and nothing can be added. Nothing is deleted.
				</p>
			{/if}
		{/if}
		{#if error}<p class="text-sm text-danger" role="alert">{error}</p>{/if}
	</form>
	{#snippet footer()}
		<Button variant="ghost" onclick={() => (open = false)}>Cancel</Button>
		<Button
			type="submit"
			form="grant-form"
			variant={form.planId ? 'primary' : 'danger'}
			loading={busy}
			disabled={!plans}
		>
			{form.planId ? 'Set plan' : 'End plan now'}
		</Button>
	{/snippet}
</Modal>
