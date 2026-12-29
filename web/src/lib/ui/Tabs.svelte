<script lang="ts" module>
	import type { LucideIcon } from '@lucide/svelte';
	export type TabItem<V extends string = string> = {
		value: V;
		label: string;
		icon?: LucideIcon;
		/** Small counter after the label, e.g. Queue 3, People 3 / 5. */
		count?: number | string | null;
		disabled?: boolean;
	};
</script>

<script lang="ts" generics="V extends string = string">
	import { Tabs } from 'bits-ui';
	import type { Snippet } from 'svelte';

	type Props = {
		value: V;
		items: TabItem<V>[];
		/** Accessible name for the tab list. */
		label?: string;
		/** Stretch triggers to fill the width (phones). */
		fill?: boolean;
		/** Extra content at the end of the tab row (e.g. a ⚙ button). */
		aside?: Snippet;
		class?: string;
		listClass?: string;
		onValueChange?: (value: V) => void;
		/** `<TabPanel value="…">` children. */
		children?: Snippet;
	};

	let {
		value = $bindable(),
		items,
		label,
		fill = false,
		aside,
		class: klass = '',
		listClass = '',
		onValueChange,
		children
	}: Props = $props();

	let list = $state<HTMLElement | null>(null);
	// More tabs than fit: the chosen one scrolls into view (sideways only, the page stays put).
	$effect(() => {
		void [value, items];
		if (!list || list.scrollWidth <= list.clientWidth) return;
		const el = list.querySelector<HTMLElement>('[data-state=active]');
		if (!el) return;
		const box = list.getBoundingClientRect();
		const tab = el.getBoundingClientRect();
		if (tab.left < box.left) list.scrollLeft -= box.left - tab.left;
		else if (tab.right > box.right) list.scrollLeft += tab.right - box.right;
	});

	const getValue = (): string => value;
	// eslint can't see the `generics` attribute; svelte-check needs these casts.
	function setValue(v: string) {
		// eslint-disable-next-line @typescript-eslint/no-unnecessary-type-assertion
		value = v as V;
	}
	function changed(v: string) {
		// eslint-disable-next-line @typescript-eslint/no-unnecessary-type-assertion
		onValueChange?.(v as V);
	}
</script>

<Tabs.Root
	bind:value={getValue, setValue}
	onValueChange={changed}
	class={['flex min-h-0 flex-col', klass]}
>
	<div class={['flex items-center gap-2 border-b border-line', listClass]}>
		<Tabs.List
			bind:ref={list}
			aria-label={label}
			class={['-mb-px flex min-w-0 overflow-x-auto', fill ? 'flex-1' : 'gap-1']}
		>
			{#each items as item (item.value)}
				<Tabs.Trigger
					value={item.value}
					disabled={item.disabled}
					class={[
						'relative inline-flex h-11 shrink-0 items-center justify-center gap-2 border-b-2 border-transparent px-3 text-base font-medium whitespace-nowrap',
						'text-muted transition-colors duration-150 ease-out hover:text-text disabled:cursor-not-allowed disabled:opacity-50',
						'data-[state=active]:border-accent data-[state=active]:text-text',
						fill && 'flex-1'
					]}
				>
					{#if item.icon}<item.icon size={16} strokeWidth={1.75} aria-hidden="true" />{/if}
					{item.label}
					{#if item.count != null}
						<span
							class="min-w-5 rounded-full bg-surface-3 px-1.5 text-center text-xs leading-5 font-medium whitespace-nowrap text-muted tabular"
						>
							{item.count}
						</span>
					{/if}
				</Tabs.Trigger>
			{/each}
		</Tabs.List>
		{@render aside?.()}
	</div>
	{@render children?.()}
</Tabs.Root>
