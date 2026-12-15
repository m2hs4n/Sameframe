<script lang="ts">
	import ChevronRight from '@lucide/svelte/icons/chevron-right';
	import Folder from '@lucide/svelte/icons/folder';
	import FolderOpen from '@lucide/svelte/icons/folder-open';
	import Library from '@lucide/svelte/icons/library';
	import { SvelteSet } from 'svelte/reactivity';
	import type { Folder as FolderT } from '#lib/api';
	import { buildTree, folderPath, type TreeNode } from './library';

	type Props = {
		folders: FolderT[];
		/** Selected folder id (null = library root). */
		value: string | null;
		/** Folders that can't be chosen (e.g. the ones being moved and their contents). */
		disabled?: Set<string>;
		disabledHint?: string;
		onselect: (id: string | null) => void;
	};
	let { folders, value, disabled, disabledHint = 'Can’t move here', onselect }: Props = $props();

	const tree = $derived(buildTree(folders));
	const expanded = new SvelteSet<string>();

	// Open the path down to the selected folder.
	$effect(() => {
		for (const f of folderPath(folders, value)) if (f.id !== value) expanded.add(f.id);
	});

	function toggle(id: string) {
		if (expanded.has(id)) expanded.delete(id);
		else expanded.add(id);
	}

	function onkeydown(e: KeyboardEvent, node: TreeNode) {
		if (e.key === 'ArrowRight' && node.children.length && !expanded.has(node.folder.id)) {
			e.preventDefault();
			expanded.add(node.folder.id);
		} else if (e.key === 'ArrowLeft' && expanded.has(node.folder.id)) {
			e.preventDefault();
			expanded.delete(node.folder.id);
		}
	}

	const rowClass =
		'flex min-h-11 w-full min-w-0 items-center gap-2 rounded-control pr-3 text-left text-base transition-colors duration-100 sm:min-h-9';
</script>

{#snippet row(node: TreeNode)}
	{@const id = node.folder.id}
	{@const isOff = disabled?.has(id) ?? false}
	{@const open = expanded.has(id)}
	{@const selected = value === id}
	<li role="none">
		<div class="flex items-center" style:padding-left="{node.depth * 16}px">
			{#if node.children.length}
				<button
					type="button"
					class="flex size-9 shrink-0 items-center justify-center rounded-control text-muted hover:bg-surface-2 hover:text-text sm:size-7"
					aria-label="{open ? 'Collapse' : 'Expand'} {node.folder.name}"
					aria-expanded={open}
					onclick={() => toggle(id)}
				>
					<ChevronRight
						size={16}
						strokeWidth={1.75}
						class={['transition-transform duration-150', open && 'rotate-90']}
						aria-hidden="true"
					/>
				</button>
			{:else}
				<span class="size-9 shrink-0 sm:size-7" aria-hidden="true"></span>
			{/if}
			<button
				type="button"
				role="treeitem"
				aria-selected={selected}
				aria-expanded={node.children.length ? open : undefined}
				aria-disabled={isOff || undefined}
				title={isOff ? disabledHint : undefined}
				class={[
					rowClass,
					'pl-2',
					isOff
						? 'cursor-not-allowed text-faint'
						: selected
							? 'bg-accent-soft font-medium text-text'
							: 'text-text hover:bg-surface-2'
				]}
				onclick={() => !isOff && onselect(id)}
				onkeydown={(e) => onkeydown(e, node)}
			>
				{#if selected || open}
					<FolderOpen
						size={16}
						strokeWidth={1.75}
						class={['shrink-0', selected ? 'text-accent' : 'text-muted']}
						aria-hidden="true"
					/>
				{:else}
					<Folder size={16} strokeWidth={1.75} class="shrink-0 text-muted" aria-hidden="true" />
				{/if}
				<span class="truncate">{node.folder.name}</span>
			</button>
		</div>
		{#if open && node.children.length}
			<ul role="group">
				{#each node.children as child (child.folder.id)}
					{@render row(child)}
				{/each}
			</ul>
		{/if}
	</li>
{/snippet}

<ul role="tree" aria-label="Folders" class="flex flex-col gap-0.5">
	<li role="none">
		<button
			type="button"
			role="treeitem"
			aria-selected={value === null}
			class={[
				rowClass,
				'pl-3',
				value === null ? 'bg-accent-soft font-medium' : 'hover:bg-surface-2'
			]}
			onclick={() => onselect(null)}
		>
			<Library
				size={16}
				strokeWidth={1.75}
				class={['shrink-0', value === null ? 'text-accent' : 'text-muted']}
				aria-hidden="true"
			/>
			<span class="truncate">Library</span>
		</button>
		{#if tree.length}
			<ul role="group" class="mt-0.5 flex flex-col gap-0.5">
				{#each tree as node (node.folder.id)}
					{@render row(node)}
				{/each}
			</ul>
		{/if}
	</li>
</ul>
