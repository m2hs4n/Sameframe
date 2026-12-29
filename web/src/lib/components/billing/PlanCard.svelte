<script lang="ts">
	import Check from '@lucide/svelte/icons/check';
	import type { Plan } from '#lib/api';
	import { Badge, Button } from '#lib/ui';
	import { planPrice } from '#lib/billing/price.ts';
	import { planLines, type PlanAction } from '#lib/billing/plans.ts';

	/**
	 * One plan on a pricing grid (PRODUCTION §12.1, §12.3): name, price with period, description,
	 * what it includes, and one button. The highlighted plan carries the accent border and a
	 * "Most popular" tag. All plan texts are the operator's and are rendered as text.
	 */
	type Props = {
		plan: Plan;
		action: PlanAction;
		/** A link instead of a button (landing page: to sign-up). */
		href?: string;
		busy?: boolean;
		/** Marks the visitor's active plan. */
		current?: boolean;
		onselect?: (plan: Plan, action: PlanAction) => void;
		/** Heading level of the plan name (keep the page's outline in order). */
		headingLevel?: 2 | 3;
		class?: string;
	};

	let {
		plan,
		action,
		href,
		busy = false,
		current = false,
		onselect,
		headingLevel = 3,
		class: klass = ''
	}: Props = $props();

	const price = $derived(planPrice(plan));
	const lines = $derived(planLines(plan));
	const id = $derived(`plan-${plan.id}`);
	const note = $derived(action.disabled ? action.reason : action.note);
</script>

<article
	aria-labelledby="{id}-name"
	class={[
		'relative flex h-full flex-col rounded-card border bg-surface p-5 sm:p-6',
		plan.highlight ? 'border-accent shadow-[0_0_0_1px_var(--accent)]' : 'border-line',
		klass
	]}
>
	{#if plan.highlight}
		<span
			class="absolute -top-3 left-5 inline-flex h-6 items-center rounded-full bg-accent px-2.5 text-xs font-semibold text-accent-ink sm:left-6"
		>
			Most popular
		</span>
	{/if}

	<div class="flex items-start justify-between gap-3">
		<svelte:element
			this={`h${headingLevel}`}
			id="{id}-name"
			class="min-w-0 text-md font-semibold break-words text-text"
		>
			{plan.name}
		</svelte:element>
		{#if current}<Badge tone="ok" class="mt-0.5">Current plan</Badge>{/if}
	</div>
	{#if plan.description}
		<p class="mt-1 text-base break-words text-muted">{plan.description}</p>
	{/if}

	<p class="mt-5 flex flex-wrap items-baseline gap-x-2 gap-y-1">
		<span class="text-2xl font-semibold tracking-tight text-text tabular">{price.amount}</span>
		{#if price.period}<span class="text-base text-muted">{price.period}</span>{/if}
	</p>

	<ul
		class="mt-5 flex flex-col gap-2.5 border-t border-line pt-5"
		aria-label="Included in {plan.name}"
	>
		{#each lines as line, i (i)}
			<li class="flex items-start gap-2.5 text-base text-text">
				<Check size={16} strokeWidth={2} class="mt-0.5 shrink-0 text-accent" aria-hidden="true" />
				<span class="min-w-0 break-words">{line}</span>
			</li>
		{/each}
	</ul>

	<div class="mt-auto flex flex-col gap-2 pt-6">
		<Button
			variant={plan.highlight || action.kind === 'renew' ? 'primary' : 'secondary'}
			block
			href={href && !action.disabled ? href : undefined}
			loading={busy}
			disabled={action.disabled}
			aria-describedby={note ? `${id}-note` : undefined}
			onclick={href ? undefined : () => onselect?.(plan, action)}
		>
			{action.label}
		</Button>
		{#if note}
			<p id="{id}-note" class="text-center text-sm text-muted">{note}</p>
		{/if}
	</div>
</article>
