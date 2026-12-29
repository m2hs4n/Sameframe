<script lang="ts">
	/** The slim line above a demo room (PRODUCTION §12.4). */
	import { account } from '#lib/account.svelte.ts';
	import { PLANS_HREF } from '#lib/plan-required.ts';
	import { session } from '#lib/session.svelte.ts';

	let { capacity }: { capacity: number | null } = $props();

	const subscribed = $derived(session.isAdmin || account.hasPlan);
	const people = $derived(
		capacity === null ? '' : capacity === 1 ? ', one person' : `, up to ${capacity} people`
	);
</script>

<p
	class="flex min-h-9 items-center justify-center gap-3 border-b border-line bg-accent-soft px-3 py-1.5 text-sm text-text"
	data-testid="demo-banner"
>
	{#if subscribed}
		Demo room
	{:else}
		<span>Demo room — one film{people}</span>
		<a href={PLANS_HREF} class="shrink-0 font-semibold text-accent hover:underline">See plans</a>
	{/if}
</p>
