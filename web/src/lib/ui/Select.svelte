<script lang="ts" module>
	export type SelectOption<V extends string = string> = {
		value: V;
		label: string;
		disabled?: boolean;
	};
</script>

<script lang="ts" generics="V extends string = string">
	import ChevronDown from '@lucide/svelte/icons/chevron-down';
	import type { HTMLSelectAttributes } from 'svelte/elements';

	type Props = Omit<HTMLSelectAttributes, 'value' | 'size'> & {
		value?: V;
		options: SelectOption<V>[];
		invalid?: boolean;
		size?: 'sm' | 'md';
		ref?: HTMLSelectElement | null;
	};

	let {
		value = $bindable(),
		options,
		invalid = false,
		size = 'md',
		class: klass = '',
		ref = $bindable(null),
		...rest
	}: Props = $props();
</script>

<!-- A styled native <select>: best accessibility and the platform picker on phones. -->
<div class={['relative flex w-full items-center', klass]}>
	<select
		bind:this={ref}
		bind:value
		aria-invalid={invalid ? 'true' : undefined}
		class={[
			'w-full min-w-0 cursor-pointer appearance-none rounded-control border bg-surface-2 pr-9 text-text',
			'transition-colors duration-150 ease-out hover:border-faint/60',
			'focus-visible:border-accent focus-visible:ring-2 focus-visible:ring-accent/30 focus-visible:outline-none',
			'disabled:cursor-not-allowed disabled:opacity-60',
			size === 'sm' ? 'h-9 pl-2.5 text-sm sm:h-8' : 'h-11 pl-3 text-md sm:h-10 sm:text-base',
			invalid ? 'border-danger' : 'border-line'
		]}
		{...rest}
	>
		{#each options as o (o.value)}
			<option value={o.value} disabled={o.disabled}>{o.label}</option>
		{/each}
	</select>
	<ChevronDown
		size={16}
		strokeWidth={1.75}
		class="pointer-events-none absolute right-3 text-muted"
		aria-hidden="true"
	/>
</div>
