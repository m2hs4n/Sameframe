<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { HTMLAttributes } from 'svelte/elements';

	type Props = HTMLAttributes<HTMLDivElement> & {
		padding?: 'none' | 'sm' | 'md';
		children: Snippet;
	};

	let { padding = 'md', class: klass = '', children, ...rest }: Props = $props();
	const pads = { none: '', sm: 'p-3', md: 'p-4 sm:p-5' };
</script>

<div class={['rounded-card border border-line bg-surface', pads[padding], klass]} {...rest}>
	{@render children()}
</div>
