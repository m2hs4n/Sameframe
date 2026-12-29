<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { Plan } from '#lib/api';

	/**
	 * Pricing cards in rows of up to three, centred, each 280–380 px wide (one column on
	 * phones). The highlighted card's tag needs room above the row, hence the top padding.
	 */
	type Props = { plans: Plan[]; card: Snippet<[Plan]>; class?: string };
	let { plans, card, class: klass = '' }: Props = $props();
</script>

<ul class={['flex flex-wrap justify-center gap-x-5 gap-y-8 pt-3 lg:gap-6', klass]}>
	{#each plans as plan (plan.id)}
		<li
			class="w-full max-w-[380px] sm:w-[calc(50%-10px)] lg:w-[calc((100%-48px)/3)] lg:min-w-[280px]"
		>
			{@render card(plan)}
		</li>
	{/each}
</ul>
