<script lang="ts">
	/** Create or edit a plan (PRODUCTION §12.5), with the pricing card as it will look. */
	import Plus from '@lucide/svelte/icons/plus';
	import X from '@lucide/svelte/icons/x';
	import { admin, type Plan } from '#lib/api';
	import { Button, Checkbox, Field, Input, Modal, Switch, toast } from '#lib/ui';
	import { fieldError } from '#lib/admin/fields.ts';
	import { focusInvalid } from '#lib/admin/focus.ts';
	import {
		formToPlan,
		MAX_PERK_LENGTH,
		MAX_PERKS,
		newPlanForm,
		planErrorField,
		planFormErrors,
		planToForm,
		previewPlan,
		type PeriodChoice,
		type PlanForm
	} from '#lib/admin/plan-form.ts';
	import { planAction } from '#lib/billing/plans.ts';
	import PlanCard from '#lib/components/billing/PlanCard.svelte';
	import PeriodFields from './PeriodFields.svelte';

	type Props = {
		open?: boolean;
		/** null = a new plan */
		plan: Plan | null;
		plans: Plan[];
		onsaved: (plan: Plan) => void;
	};
	let { open = $bindable(false), plan, plans, onsaved }: Props = $props();

	let form = $state<PlanForm>(newPlanForm());
	let touched = $state(false);
	let busy = $state(false);
	let server = $state<{ field: keyof PlanForm | null; message: string } | null>(null);

	$effect(() => {
		if (!open) return;
		form = plan ? planToForm(plan) : newPlanForm(plans);
		touched = false;
		server = null;
	});

	const errors = $derived(planFormErrors(form));
	const err = (k: keyof PlanForm) =>
		(touched ? errors[k] : null) ?? (server?.field === k ? server.message : null);
	const preview = $derived(previewPlan(form));
	const previewAction = $derived(
		planAction(preview, { account: null, payments: { manual: true, stripe: false } })
	);
	const subscribers = $derived(plan?.subscribers ?? 0);

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		touched = true;
		server = null;
		if (busy) return;
		if (Object.keys(errors).length) return void focusInvalid('plan-form');
		busy = true;
		try {
			const body = formToPlan(form);
			const saved = plan ? await admin.updatePlan(plan.id, body) : await admin.createPlan(body);
			toast.success(plan ? `Saved “${saved.name}”` : `Created “${saved.name}”`);
			onsaved(saved);
			open = false;
		} catch (e) {
			const f = fieldError(e);
			server = { field: planErrorField(f.field), message: f.message };
			void focusInvalid('plan-form');
		} finally {
			busy = false;
		}
	}
</script>

<Modal bind:open title={plan ? `Edit “${plan.name}”` : 'New plan'} size="xl">
	<div class="grid gap-8 lg:grid-cols-[minmax(0,1fr)_300px]">
		<form id="plan-form" class="flex min-w-0 flex-col gap-4" onsubmit={submit} novalidate>
			{#if subscribers > 0}
				<p class="rounded-control bg-surface-2 px-3 py-2 text-sm text-muted">
					{subscribers === 1 ? 'One person has' : `${subscribers} people have`} this plan now. They keep
					what they bought; changes apply from the next purchase.
				</p>
			{/if}
			<Field label="Name" error={err('name')}>
				{#snippet children(a)}
					<Input {...a} bind:value={form.name} maxlength={40} autocomplete="off" />
				{/snippet}
			</Field>
			<Field label="Description" hint="One line under the name." error={err('description')}>
				{#snippet children(a)}
					<Input {...a} bind:value={form.description} maxlength={200} autocomplete="off" />
				{/snippet}
			</Field>

			<div class="grid grid-cols-2 gap-3 sm:grid-cols-4">
				<Field label="Price" error={err('price')}>
					{#snippet children(a)}
						<Input {...a} bind:value={form.price} inputmode="decimal" autocomplete="off" />
					{/snippet}
				</Field>
				<Field label="Currency" error={err('currency')}>
					{#snippet children(a)}
						<Input
							{...a}
							bind:value={form.currency}
							maxlength={3}
							autocomplete="off"
							autocapitalize="characters"
							spellcheck={false}
							class="[&_input]:uppercase"
						/>
					{/snippet}
				</Field>
				<PeriodFields
					bind:period={
						() => form.period as PeriodChoice | 'plan',
						(v) => (form.period = v === 'plan' ? '30' : v)
					}
					bind:customDays={form.customDays}
					error={err('customDays')}
				/>
			</div>
			<p class="-mt-2 text-sm text-muted">
				A price of 0 makes the plan free. Each purchase covers one period; nothing renews by itself.
			</p>

			<div class="grid grid-cols-2 gap-3 sm:grid-cols-3">
				<Field
					label="Storage (GB)"
					error={form.noStorage ? null : err('storageGb')}
					class="max-sm:col-span-2"
				>
					{#snippet children(a)}
						<Input
							{...a}
							value={form.noStorage ? '' : form.storageGb}
							oninput={(e) => (form.storageGb = e.currentTarget.value)}
							disabled={form.noStorage}
							placeholder={form.noStorage ? 'Streaming only' : ''}
							inputmode="decimal"
							autocomplete="off"
						/>
					{/snippet}
				</Field>
				<Field label="People in a room" error={err('maxViewers')}>
					{#snippet children(a)}
						<Input {...a} bind:value={form.maxViewers} inputmode="numeric" autocomplete="off" />
					{/snippet}
				</Field>
				<Field label="Rooms" error={err('maxRooms')}>
					{#snippet children(a)}
						<Input {...a} bind:value={form.maxRooms} inputmode="numeric" autocomplete="off" />
					{/snippet}
				</Field>
			</div>
			<Checkbox bind:checked={form.noStorage} label="No storage (streaming only)" />

			<fieldset class="flex flex-col border-t border-line pt-3">
				<legend class="sr-only">Extras</legend>
				<Switch
					bind:checked={() => form.downloads && !form.noStorage, (v) => (form.downloads = v)}
					disabled={form.noStorage}
					label="Downloads"
					description={form.noStorage
						? 'Needs storage: downloads are saved to the library.'
						: 'The server fetches videos from links into the library.'}
				/>
				<Switch
					bind:checked={form.calls}
					label="Calls"
					description="Voice and video in the owner’s rooms."
				/>
				<Switch
					bind:checked={form.publicLinks}
					label="Public links"
					description="Friends join the owner’s rooms without an account."
				/>
			</fieldset>

			<fieldset class="flex flex-col gap-2 border-t border-line pt-3">
				<legend class="sr-only">Extra lines on the card</legend>
				<div class="flex items-center justify-between gap-3">
					<p class="text-sm font-medium" aria-hidden="true">Extra lines on the card</p>
					<span class="text-sm text-faint tabular">{form.perks.length} of {MAX_PERKS}</span>
				</div>
				{#each form.perks.keys() as i (i)}
					<div class="flex gap-2">
						<Input
							bind:value={form.perks[i]}
							maxlength={MAX_PERK_LENGTH}
							aria-label="Line {i + 1}"
							autocomplete="off"
						/>
						<Button
							variant="ghost"
							icon={X}
							aria-label="Remove line {i + 1}"
							onclick={() => (form.perks = form.perks.filter((_, j) => j !== i))}
						/>
					</div>
				{/each}
				{#if err('perks')}<p class="text-sm text-danger" role="alert">{err('perks')}</p>{/if}
				{#if form.perks.length < MAX_PERKS}
					<Button
						size="sm"
						variant="ghost"
						icon={Plus}
						class="self-start"
						onclick={() => (form.perks = [...form.perks, ''])}
					>
						Add a line
					</Button>
				{/if}
			</fieldset>

			<fieldset class="flex flex-col border-t border-line pt-3">
				<legend class="sr-only">Pricing page</legend>
				<Switch
					bind:checked={form.visible}
					label="Visible"
					description="On the pricing page and for sale. Hidden plans still work for codes and people who have them."
				/>
				<Switch
					bind:checked={form.highlight}
					label="Most popular"
					description="Highlights the card. Only one plan can have it."
				/>
				<Field
					label="Position"
					hint="Lower numbers come first."
					error={err('sort')}
					class="mt-2 max-w-40"
				>
					{#snippet children(a)}
						<Input {...a} bind:value={form.sort} autocomplete="off" />
					{/snippet}
				</Field>
			</fieldset>
			{#if server && !server.field}
				<p class="text-sm text-danger" role="alert">{server.message}</p>
			{/if}
		</form>

		<div class="hidden lg:block">
			<div class="sticky top-0 flex flex-col gap-5">
				<p class="text-sm font-medium text-muted">Preview</p>
				<!-- A picture of the card, not a control. -->
				<div inert><PlanCard plan={preview} action={previewAction} /></div>
				{#if !form.visible}
					<p class="text-sm text-muted">Hidden: visitors don’t see this card.</p>
				{/if}
			</div>
		</div>
	</div>
	{#snippet footer()}
		<Button variant="ghost" onclick={() => (open = false)}>Cancel</Button>
		<Button type="submit" form="plan-form" variant="primary" loading={busy}>
			{plan ? 'Save plan' : 'Create plan'}
		</Button>
	{/snippet}
</Modal>
