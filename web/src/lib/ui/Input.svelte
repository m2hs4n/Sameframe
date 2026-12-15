<script lang="ts">
	import type { LucideIcon } from '@lucide/svelte';
	import type { Snippet } from 'svelte';
	import type { HTMLInputAttributes } from 'svelte/elements';

	type Props = Omit<HTMLInputAttributes, 'size'> & {
		value?: string | number | null;
		/** Marks the control invalid (red border). Field passes this for you. */
		invalid?: boolean;
		size?: 'sm' | 'md';
		/** Leading icon inside the field. */
		icon?: LucideIcon;
		/** Content at the right edge inside the field (e.g. a show/hide button). */
		trailing?: Snippet;
		ref?: HTMLInputElement | null;
	};

	let {
		value = $bindable(),
		invalid = false,
		size = 'md',
		icon: Icon,
		trailing,
		class: klass = '',
		ref = $bindable(null),
		type = 'text',
		...rest
	}: Props = $props();
</script>

<div class={['relative flex w-full items-center', klass]}>
	{#if Icon}
		<Icon
			size={size === 'sm' ? 16 : 18}
			strokeWidth={1.75}
			class="pointer-events-none absolute left-3 text-faint"
			aria-hidden="true"
		/>
	{/if}
	<input
		bind:this={ref}
		bind:value
		{type}
		aria-invalid={invalid ? 'true' : undefined}
		class={[
			'w-full min-w-0 rounded-control border bg-surface-2 text-text transition-colors duration-150 ease-out',
			'placeholder:text-faint hover:border-faint/60 focus-visible:border-accent focus-visible:outline-none',
			'focus-visible:ring-2 focus-visible:ring-accent/30 disabled:cursor-not-allowed disabled:opacity-60',
			'read-only:bg-surface read-only:focus-visible:ring-0',
			size === 'sm' ? 'h-9 px-2.5 text-sm sm:h-8' : 'h-11 px-3 text-md sm:h-10 sm:text-base',
			Icon && (size === 'sm' ? 'pl-8' : 'pl-10'),
			trailing && 'pr-11',
			invalid ? 'border-danger' : 'border-line'
		]}
		{...rest}
	/>
	{#if trailing}
		<div class="absolute right-1 flex items-center">{@render trailing()}</div>
	{/if}
</div>
