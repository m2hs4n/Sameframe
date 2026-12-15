<script lang="ts">
	type Props = { size?: 'sm' | 'md' | 'lg'; href?: string | null; class?: string };
	let { size = 'md', href = null, class: klass = '' }: Props = $props();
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
			d="M9 23V10.5c0-.8.9-1.3 1.6-.8L16 13.5l5.4-3.8c.7-.5 1.6 0 1.6.8V23"
			fill="none"
			class="stroke-accent"
			stroke-width="2.6"
			stroke-linecap="round"
			stroke-linejoin="round"
		/>
	</svg>
	<span class={['font-semibold tracking-tight text-text', text[size]]}>Matinee</span>
{/snippet}

{#if href}
	<a
		{href}
		class={['inline-flex items-center gap-2 rounded-control', klass]}
		aria-label="Matinee — rooms"
	>
		{@render inner()}
	</a>
{:else}
	<span class={['inline-flex items-center gap-2', klass]}>{@render inner()}</span>
{/if}
