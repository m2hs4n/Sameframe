<script lang="ts">
	import { Field, Input, Select } from '#lib/ui';
	import type { PeriodChoice } from '#lib/admin/plan-form.ts';

	/** How long a plan or code lasts: presets, any number of days, or no end. */
	type Props = {
		period: PeriodChoice | 'plan';
		customDays: string;
		error?: string | null;
		/** Adds "The plan’s period" as the first choice (codes). */
		allowPlan?: boolean;
	};
	let {
		period = $bindable(),
		customDays = $bindable(),
		error = null,
		allowPlan = false
	}: Props = $props();

	const options = $derived([
		...(allowPlan ? [{ value: 'plan' as const, label: 'The plan’s period' }] : []),
		{ value: '30' as const, label: '30 days' },
		{ value: '90' as const, label: '90 days' },
		{ value: '365' as const, label: '365 days' },
		{ value: 'custom' as const, label: 'Other…' },
		{ value: 'never' as const, label: 'Never expires' }
	]);
</script>

<Field label="Period">
	{#snippet children(a)}<Select {...a} bind:value={period} {options} />{/snippet}
</Field>
{#if period === 'custom'}
	<Field label="Days" {error}>
		{#snippet children(a)}
			<Input {...a} bind:value={customDays} inputmode="numeric" maxlength={4} autocomplete="off" />
		{/snippet}
	</Field>
{/if}
