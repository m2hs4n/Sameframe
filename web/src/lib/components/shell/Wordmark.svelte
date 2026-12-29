<script lang="ts">
	import { site } from '#lib/site.svelte.ts';

	type Props = {
		size?: 'sm' | 'md' | 'lg';
		href?: string | null;
		/** Accessible name of the link (default: "{site name} — rooms"). */
		label?: string;
		class?: string;
	};
	let { size = 'md', href = null, label, class: klass = '' }: Props = $props();
	const text = { sm: 'text-md', md: 'text-lg', lg: 'text-xl' };
	const mark = { sm: 18, md: 22, lg: 28 };
</script>

{#snippet inner()}
	<svg
		width={mark[size]}
		height={mark[size]}
		viewBox="0 0 32 32"
		aria-hidden="true"
		class="shrink-0"
	>
		<rect width="32" height="32" rx="8" class="fill-accent-soft" />
		<path
			d="M7 13v-2.5A3.5 3.5 0 0 1 10.5 7H13M19 7h2.5A3.5 3.5 0 0 1 25 10.5V13M25 19v2.5a3.5 3.5 0 0 1-3.5 3.5H19M13 25h-2.5A3.5 3.5 0 0 1 7 21.5V19"
			fill="none"
			class="stroke-accent"
			stroke-width="2.4"
			stroke-linecap="round"
			stroke-linejoin="round"
		/>
		<path
			d="M13.8 12.4v7.2l6-3.6z"
			class="fill-accent stroke-accent"
			stroke-width="1.2"
			stroke-linejoin="round"
		/>
	</svg>
	<span class={['min-w-0 truncate font-semibold tracking-tight text-text', text[size]]}>
		{site.name}
	</span>
{/snippet}

{#if href}
	<a
		{href}
		class={['inline-flex min-w-0 items-center gap-2 rounded-control', klass]}
		aria-label={label ?? `${site.name} — rooms`}
	>
		{@render inner()}
	</a>
{:else}
	<span class={['inline-flex min-w-0 items-center gap-2', klass]}>{@render inner()}</span>
{/if}
