<script lang="ts">
	import Sparkles from '@lucide/svelte/icons/sparkles';
	import type { Subscription } from '#lib/api';
	import { startDemo } from '#lib/account.svelte.ts';
	import { formatDate } from '#lib/billing/price.ts';
	import { Button } from '#lib/ui';

	/**
	 * The dashboard's opening card without an active plan (PRODUCTION §12.3): what is missing, the
	 * way to the plans, and the demo when there is one.
	 */
	type Props = { subscription: Subscription | null; demo: boolean; class?: string };
	let { subscription, demo, class: klass = '' }: Props = $props();

	let opening = $state(false);
	async function tryDemo() {
		opening = true;
		try {
			await startDemo();
		} finally {
			opening = false;
		}
	}

	const title = $derived(
		subscription?.expiresAt
			? `Your ${subscription.planName} plan ended on ${formatDate(subscription.expiresAt)}`
			: 'You are on no plan'
	);
</script>

<section
	aria-labelledby="plan-status-title"
	class={[
		'flex flex-col gap-4 rounded-card border border-accent/30 bg-accent-soft p-5 sm:flex-row sm:items-center sm:gap-5 sm:p-6',
		klass
	]}
>
	<span
		class="hidden size-11 shrink-0 items-center justify-center rounded-full bg-accent/15 text-accent sm:flex"
		aria-hidden="true"
	>
		<Sparkles size={20} strokeWidth={1.75} />
	</span>
	<div class="min-w-0 flex-1">
		<h2 id="plan-status-title" class="text-md font-semibold text-text">{title}</h2>
		<p class="mt-1 text-base text-muted">
			{subscription?.expiresAt
				? 'Your rooms are paused and your files are kept. Renew or pick another plan to carry on.'
				: 'Choose a plan to make rooms and watch your own films. You can still join rooms friends share with you.'}
		</p>
	</div>
	<div class="flex shrink-0 flex-col gap-2 sm:flex-row">
		{#if demo}
			<Button variant="secondary" loading={opening} onclick={tryDemo}>Try the demo</Button>
		{/if}
		<Button variant="primary" href="/billing">See plans</Button>
	</div>
</section>
