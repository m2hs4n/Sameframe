<script lang="ts" module>
	import type { LucideIcon } from '@lucide/svelte';

	export type MenuAction = {
		label: string;
		icon?: LucideIcon;
		onSelect: () => void;
		/** Destructive item (red). */
		danger?: boolean;
		disabled?: boolean;
		/** Muted text on the right, e.g. a shortcut or the reason it is disabled. */
		hint?: string;
		/** Shows a check mark (single-choice groups like Theme). */
		checked?: boolean;
		/** One muted line under the label. */
		description?: string;
	};
	export type MenuEntry = MenuAction | { separator: true } | { heading: string };
	export type MenuTriggerProps = Record<string, unknown>;
</script>

<script lang="ts">
	import { Dialog, DropdownMenu } from 'bits-ui';
	import { portalTarget } from './layer.svelte';
	import Check from '@lucide/svelte/icons/check';
	import Ellipsis from '@lucide/svelte/icons/ellipsis';
	import type { Snippet } from 'svelte';
	import { MediaQuery } from 'svelte/reactivity';
	import Button from './Button.svelte';

	type Props = {
		items: (MenuEntry | false | null | undefined)[];
		/** Accessible name of the default trigger; also the action-sheet title on phones. */
		label: string;
		/**
		 * Custom trigger. Spread the props onto ONE button:
		 * `{#snippet trigger(props)}<button {...props}>…</button>{/snippet}`
		 */
		trigger?: Snippet<[MenuTriggerProps]>;
		align?: 'start' | 'center' | 'end';
		side?: 'top' | 'bottom';
		/** Size of the default ⋯ trigger. */
		size?: 'sm' | 'md';
		open?: boolean;
		class?: string;
	};

	let {
		items,
		label,
		trigger,
		align = 'end',
		side = 'bottom',
		size = 'sm',
		open = $bindable(false),
		class: klass = ''
	}: Props = $props();

	// Below `sm` the menu becomes an action sheet (DESIGN §3).
	const phone = new MediaQuery('max-width: 639.98px', false);
	const entries = $derived(items.filter((i): i is MenuEntry => !!i));

	function isAction(e: MenuEntry): e is MenuAction {
		return 'onSelect' in e;
	}

	function run(item: MenuAction) {
		open = false;
		// Let the menu close (and return focus) before the action opens e.g. a dialog.
		setTimeout(item.onSelect, 0);
	}

	const itemClass =
		'flex w-full cursor-pointer items-center gap-3 rounded-[6px] px-2.5 text-left outline-none select-none transition-colors duration-100 data-[disabled]:cursor-not-allowed data-[disabled]:opacity-50';
</script>

{#snippet defaultTrigger(props: MenuTriggerProps)}
	<Button {...props} variant="ghost" {size} icon={Ellipsis} aria-label={label} class={klass} />
{/snippet}

{#snippet itemLabel(entry: MenuAction)}
	{#if entry.description}
		<span class="flex min-w-0 flex-1 flex-col">
			<span class="truncate">{entry.label}</span>
			<span class="text-sm text-muted">{entry.description}</span>
		</span>
	{:else}
		<span class="flex-1 truncate">{entry.label}</span>
	{/if}
{/snippet}

{#snippet renderTrigger(props: MenuTriggerProps)}
	{#if trigger}{@render trigger(props)}{:else}{@render defaultTrigger(props)}{/if}
{/snippet}

{#if phone.current}
	{@render renderTrigger({
		'aria-haspopup': 'dialog',
		'aria-expanded': open,
		onclick: (e: MouseEvent) => {
			e.preventDefault();
			e.stopPropagation();
			open = true;
		}
	})}
	<Dialog.Root bind:open>
		<Dialog.Portal to={portalTarget()}>
			<Dialog.Overlay
				class="fixed inset-0 z-40 bg-scrim data-[state=closed]:animate-fade-out data-[state=open]:animate-fade-in"
			/>
			<Dialog.Content
				class="fixed inset-x-0 bottom-0 z-50 max-h-[85dvh] overflow-y-auto rounded-t-sheet border-t border-line bg-surface px-2 pt-2 pb-[max(8px,env(safe-area-inset-bottom))] shadow-float outline-none data-[state=closed]:animate-sheet-out data-[state=open]:animate-sheet-in"
			>
				<div class="mx-auto mb-1 h-1 w-10 rounded-full bg-surface-3" aria-hidden="true"></div>
				<Dialog.Title class="truncate px-3 py-2 text-sm font-medium text-muted">
					{label}
				</Dialog.Title>
				<ul class="flex flex-col">
					{#each entries as entry, i (i)}
						<li>
							{#if isAction(entry)}
								{@const Icon = entry.icon}
								<button
									type="button"
									aria-current={entry.checked ? 'true' : undefined}
									disabled={entry.disabled}
									onclick={() => run(entry)}
									class={[
										itemClass,
										entry.description ? 'min-h-12 py-2' : 'h-12',
										'text-md hover:bg-surface-2 active:bg-surface-3 disabled:cursor-not-allowed disabled:opacity-50',
										entry.danger ? 'text-danger' : 'text-text'
									]}
								>
									{#if Icon}<Icon size={18} strokeWidth={1.75} aria-hidden="true" />{/if}
									{@render itemLabel(entry)}
									{#if entry.hint}<span class="text-sm text-faint">{entry.hint}</span>{/if}
									{#if entry.checked}<Check
											size={18}
											strokeWidth={2}
											class="text-accent"
											aria-hidden="true"
										/>{/if}
								</button>
							{:else if 'separator' in entry}
								<div class="mx-2 my-1 h-px bg-line" role="separator"></div>
							{:else}
								<div class="px-3 pt-2 pb-1 text-xs font-medium text-faint">{entry.heading}</div>
							{/if}
						</li>
					{/each}
				</ul>
				<Dialog.Close
					class="mt-1 flex h-12 w-full items-center justify-center rounded-[6px] text-md font-medium text-muted hover:bg-surface-2"
				>
					Cancel
				</Dialog.Close>
			</Dialog.Content>
		</Dialog.Portal>
	</Dialog.Root>
{:else}
	<DropdownMenu.Root bind:open>
		<DropdownMenu.Trigger>
			{#snippet child({ props })}
				{@render renderTrigger(props)}
			{/snippet}
		</DropdownMenu.Trigger>
		<DropdownMenu.Portal to={portalTarget()}>
			<DropdownMenu.Content
				{align}
				{side}
				sideOffset={6}
				collisionPadding={8}
				class="z-50 max-h-[var(--bits-dropdown-menu-content-available-height)] min-w-48 overflow-y-auto rounded-card border border-line bg-surface p-1 shadow-float outline-none data-[state=closed]:animate-fade-out data-[state=open]:animate-pop-in"
			>
				{#each entries as entry, i (i)}
					{#if isAction(entry)}
						{@const Icon = entry.icon}
						<DropdownMenu.Item
							disabled={entry.disabled}
							onSelect={() => run(entry)}
							class={[
								itemClass,
								entry.description ? 'min-h-9 max-w-80 py-1.5' : 'h-9',
								'text-base data-[highlighted]:bg-surface-2',
								entry.danger ? 'text-danger' : 'text-text'
							]}
						>
							{#if Icon}<Icon size={16} strokeWidth={1.75} aria-hidden="true" />{/if}
							{@render itemLabel(entry)}
							{#if entry.hint}<span class="text-sm text-faint">{entry.hint}</span>{/if}
							{#if entry.checked}<Check
									size={16}
									strokeWidth={2}
									class="text-accent"
									aria-hidden="true"
								/>{/if}
						</DropdownMenu.Item>
					{:else if 'separator' in entry}
						<DropdownMenu.Separator class="mx-1 my-1 h-px bg-line" />
					{:else}
						<div role="presentation" class="px-2.5 pt-2 pb-1 text-xs font-medium text-faint">
							{entry.heading}
						</div>
					{/if}
				{/each}
			</DropdownMenu.Content>
		</DropdownMenu.Portal>
	</DropdownMenu.Root>
{/if}
