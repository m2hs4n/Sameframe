<script lang="ts" module>
	export type PopoverTriggerProps = Record<string, unknown>;
</script>

<script lang="ts">
	/**
	 * A floating panel for richer content than a Menu (sliders, selects). Like Menu it becomes a
	 * bottom sheet below `sm` (DESIGN §3); `sheet` forces the sheet at any width.
	 */
	import { Dialog, Popover } from 'bits-ui';
	import { portalTarget } from './layer.svelte';
	import type { Snippet } from 'svelte';
	import { MediaQuery } from 'svelte/reactivity';

	type Props = {
		open?: boolean;
		/** Accessible name; also the sheet's title on phones. */
		label: string;
		/** Hide the sheet title visually (still announced). */
		hideLabel?: boolean;
		/** Spread the props onto ONE button. */
		trigger: Snippet<[PopoverTriggerProps]>;
		side?: 'top' | 'bottom' | 'left' | 'right';
		align?: 'start' | 'center' | 'end';
		/** Always a bottom sheet. */
		sheet?: boolean;
		class?: string;
		onOpenChange?: (open: boolean) => void;
		children: Snippet;
	};

	let {
		open = $bindable(false),
		label,
		hideLabel = false,
		trigger,
		side = 'bottom',
		align = 'start',
		sheet = false,
		class: klass = '',
		onOpenChange,
		children
	}: Props = $props();

	const phone = new MediaQuery('max-width: 639.98px', false);
	const asSheet = $derived(sheet || phone.current);
</script>

{#if asSheet}
	{@render trigger({
		'aria-haspopup': 'dialog',
		'aria-expanded': open,
		onclick: (e: MouseEvent) => {
			e.preventDefault();
			e.stopPropagation();
			open = true;
			onOpenChange?.(true);
		}
	})}
	<Dialog.Root bind:open {onOpenChange}>
		<Dialog.Portal to={portalTarget()}>
			<Dialog.Overlay
				class="fixed inset-0 z-40 bg-scrim data-[state=closed]:animate-fade-out data-[state=open]:animate-fade-in"
			/>
			<Dialog.Content
				class={[
					'fixed inset-x-0 bottom-0 z-50 max-h-[90dvh] overflow-y-auto rounded-t-sheet border-t border-line bg-surface px-3 pt-2 pb-[max(12px,env(safe-area-inset-bottom))] shadow-float outline-none data-[state=closed]:animate-sheet-out data-[state=open]:animate-sheet-in',
					klass
				]}
			>
				<div class="mx-auto mb-1 h-1 w-10 rounded-full bg-surface-3" aria-hidden="true"></div>
				<Dialog.Title
					class={hideLabel ? 'sr-only' : 'truncate px-1 py-2 text-sm font-medium text-muted'}
				>
					{label}
				</Dialog.Title>
				{@render children()}
			</Dialog.Content>
		</Dialog.Portal>
	</Dialog.Root>
{:else}
	<Popover.Root bind:open {onOpenChange}>
		<Popover.Trigger>
			{#snippet child({ props })}
				{@render trigger(props)}
			{/snippet}
		</Popover.Trigger>
		<Popover.Portal to={portalTarget()}>
			<Popover.Content
				{side}
				{align}
				sideOffset={6}
				collisionPadding={8}
				aria-label={label}
				class={[
					'z-50 max-h-[var(--bits-popover-content-available-height)] w-72 overflow-y-auto rounded-card border border-line bg-surface p-3 shadow-float outline-none data-[state=closed]:animate-fade-out data-[state=open]:animate-pop-in',
					klass
				]}
			>
				{@render children()}
			</Popover.Content>
		</Popover.Portal>
	</Popover.Root>
{/if}
