<script lang="ts" module>
	import type { LucideIcon } from '@lucide/svelte';
	export type SegmentedOption<V extends string = string> = {
		value: V;
		label: string;
		icon?: LucideIcon;
		/** Show only the icon (label becomes the aria-label). */
		iconOnly?: boolean;
	};
</script>

<script lang="ts" generics="V extends string = string">
	type Props = {
		value: V;
		options: SegmentedOption<V>[];
		/** Accessible name of the group. */
		label: string;
		size?: 'sm' | 'md';
		block?: boolean;
		class?: string;
		onchange?: (value: V) => void;
	};

	let {
		value = $bindable(),
		options,
		label,
		size = 'md',
		block = false,
		class: klass = '',
		onchange
	}: Props = $props();

	let buttons: HTMLButtonElement[] = $state([]);

	function select(v: V) {
		value = v;
		onchange?.(v);
	}

	function onkeydown(e: KeyboardEvent, i: number) {
		const dir =
			e.key === 'ArrowRight' || e.key === 'ArrowDown'
				? 1
				: e.key === 'ArrowLeft' || e.key === 'ArrowUp'
					? -1
					: 0;
		if (!dir) return;
		e.preventDefault();
		const next = (i + dir + options.length) % options.length;
		select(options[next].value);
		buttons[next]?.focus();
	}
</script>

<div
	role="radiogroup"
	aria-label={label}
	class={[
		'inline-flex rounded-control border border-line bg-surface-2 p-0.5',
		block && 'flex w-full',
		klass
	]}
>
	{#each options as o, i (o.value)}
		{@const active = o.value === value}
		<button
			bind:this={buttons[i]}
			type="button"
			role="radio"
			aria-checked={active}
			aria-label={o.iconOnly ? o.label : undefined}
			tabindex={active ? 0 : -1}
			onclick={() => select(o.value)}
			onkeydown={(e) => onkeydown(e, i)}
			class={[
				'inline-flex items-center justify-center gap-1.5 rounded-[6px] font-medium transition-colors duration-150 ease-out',
				size === 'sm' ? 'h-8 px-2.5 text-sm sm:h-7' : 'h-10 px-3 sm:h-8',
				o.iconOnly && (size === 'sm' ? 'w-8 px-0 sm:w-7' : 'w-10 px-0 sm:w-9'),
				block && 'flex-1',
				active ? 'bg-surface-3 text-text shadow-sm' : 'text-muted hover:text-text'
			]}
		>
			{#if o.icon}<o.icon size={16} strokeWidth={1.75} aria-hidden="true" />{/if}
			{#if !o.iconOnly}<span>{o.label}</span>{/if}
		</button>
	{/each}
</div>
