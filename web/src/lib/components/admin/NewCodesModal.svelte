<script lang="ts">
	import { admin, type Plan, type Voucher } from '#lib/api';
	import { Button, Field, Input, Modal, Select } from '#lib/ui';
	import { fieldError } from '#lib/admin/fields.ts';
	import {
		newVoucherForm,
		voucherBody,
		voucherFormErrors,
		type VoucherForm
	} from '#lib/admin/vouchers.ts';
	import PeriodFields from './PeriodFields.svelte';

	type Props = { open?: boolean; plans: Plan[]; oncreated: (batch: Voucher[]) => void };
	let { open = $bindable(false), plans, oncreated }: Props = $props();

	let form = $state<VoucherForm>(newVoucherForm());
	let touched = $state(false);
	let busy = $state(false);
	let server = $state<{ field: string | null; message: string } | null>(null);

	$effect(() => {
		if (!open) return;
		form = newVoucherForm(plans[0]?.id);
		touched = false;
		server = null;
	});

	const errors = $derived(voucherFormErrors(form));
	const err = (k: keyof VoucherForm) =>
		(touched ? errors[k] : null) ?? (server?.field === k ? server.message : null);
	const shown = $derived(!!server?.field && server.field in form);

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		touched = true;
		server = null;
		if (busy || Object.keys(errors).length) return;
		busy = true;
		try {
			oncreated(await admin.createVouchers(voucherBody(form)));
			open = false;
		} catch (e) {
			server = fieldError(e);
		} finally {
			busy = false;
		}
	}
</script>

<Modal
	bind:open
	title="Generate codes"
	description="Each code gives its plan without payment."
	size="md"
>
	<form id="codes-form" class="flex flex-col gap-4" onsubmit={submit} novalidate>
		<Field label="Plan" error={err('planId')}>
			{#snippet children(a)}
				<Select
					{...a}
					bind:value={form.planId}
					options={plans.map((p) => ({
						value: p.id,
						label: p.visible ? p.name : `${p.name} (hidden)`
					}))}
				/>
			{/snippet}
		</Field>
		<div class="grid grid-cols-2 gap-3">
			<Field label="How many codes" error={err('count')}>
				{#snippet children(a)}
					<Input {...a} bind:value={form.count} inputmode="numeric" autocomplete="off" />
				{/snippet}
			</Field>
			<Field label="Uses each" error={err('maxUses')}>
				{#snippet children(a)}
					<Input {...a} bind:value={form.maxUses} inputmode="numeric" autocomplete="off" />
				{/snippet}
			</Field>
			<PeriodFields
				allowPlan
				bind:period={form.period}
				bind:customDays={form.customDays}
				error={err('customDays')}
			/>
			<Field
				label="Codes expire after (days)"
				hint="Empty: never."
				error={err('expiresInDays')}
				class="col-span-2"
			>
				{#snippet children(a)}
					<Input {...a} bind:value={form.expiresInDays} inputmode="numeric" autocomplete="off" />
				{/snippet}
			</Field>
		</div>
		<Field label="Note (optional)" hint="Only admins see it." error={err('note')}>
			{#snippet children(a)}
				<Input {...a} bind:value={form.note} maxlength={500} autocomplete="off" />
			{/snippet}
		</Field>
		{#if server && !shown}<p class="text-sm text-danger" role="alert">{server.message}</p>{/if}
	</form>
	{#snippet footer()}
		<Button variant="ghost" onclick={() => (open = false)}>Cancel</Button>
		<Button type="submit" form="codes-form" variant="primary" loading={busy}>Generate</Button>
	{/snippet}
</Modal>
