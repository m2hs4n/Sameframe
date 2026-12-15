<script lang="ts">
	import type { Snippet } from 'svelte';

	type Props = {
		title: string;
		description?: string;
		/** Buttons on the right (wrap below the title on phones). */
		actions?: Snippet;
		class?: string;
	};
	let { title, description, actions, class: klass = '' }: Props = $props();
</script>

<div class={['flex flex-wrap items-end justify-between gap-x-4 gap-y-3', klass]}>
	<div class="min-w-0">
		<h1 class="text-xl font-semibold tracking-tight sm:text-2xl">{title}</h1>
		{#if description}<p class="mt-1 text-base text-muted">{description}</p>{/if}
	</div>
	{#if actions}<div class="flex shrink-0 flex-wrap items-center gap-2">
			{@render actions()}
		</div>{/if}
</div>
