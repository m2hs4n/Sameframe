<script lang="ts">
	import type { LucideIcon } from '@lucide/svelte';
	import type { Snippet } from 'svelte';

	type Props = {
		icon?: LucideIcon;
		/** One sentence. */
		title: string;
		description?: string;
		/** Usually one Button. */
		children?: Snippet;
		compact?: boolean;
		class?: string;
	};

	let {
		icon: Icon,
		title,
		description,
		children,
		compact = false,
		class: klass = ''
	}: Props = $props();
</script>

<div
	class={[
		'flex flex-col items-center justify-center text-center',
		compact
			? 'gap-2 px-4 py-8'
			: 'gap-3 rounded-card border border-dashed border-line px-6 py-12 sm:py-16',
		klass
	]}
>
	{#if Icon}
		<div
			class={[
				'flex items-center justify-center rounded-full bg-surface-2 text-muted',
				compact ? 'size-10' : 'size-12'
			]}
		>
			<Icon size={compact ? 18 : 22} strokeWidth={1.75} aria-hidden="true" />
		</div>
	{/if}
	<p class={['max-w-sm text-balance text-text', compact ? 'text-base' : 'text-md font-medium']}>
		{title}
	</p>
	{#if description}<p class="max-w-sm text-base text-balance text-muted">{description}</p>{/if}
	{#if children}<div class="mt-1 flex flex-wrap justify-center gap-2">
			{@render children()}
		</div>{/if}
</div>
