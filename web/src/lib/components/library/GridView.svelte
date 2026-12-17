<script lang="ts">
	import FolderIcon from '@lucide/svelte/icons/folder';
	import { Checkbox, Menu } from '#lib/ui';
	import { formatBytes } from '#lib/format.ts';
	import CcBadge from './CcBadge.svelte';
	import FileBadges from './FileBadges.svelte';
	import FileThumb from './FileThumb.svelte';
	import { longpress } from './longpress';
	import { fileKey, folderKey, type ViewProps } from './types';

	let {
		folders,
		files,
		selected,
		selectable,
		ontoggle,
		folderMenu,
		fileMenu,
		onopen,
		highlight = null,
		locate
	}: ViewProps = $props();

	const selecting = $derived(selected.size > 0);

	function scrollTo(node: HTMLElement) {
		node.scrollIntoView({ block: 'center' });
	}

	const href = (id: string) => `/library/${encodeURIComponent(id)}`;
	const gridClass = 'grid grid-cols-2 gap-3 sm:grid-cols-3 sm:gap-4 lg:grid-cols-4 xl:grid-cols-5';
</script>

{#if folders.length}
	<ul class="grid grid-cols-2 gap-2 sm:grid-cols-3 sm:gap-3 lg:grid-cols-4 xl:grid-cols-5">
		{#each folders as folder (folder.id)}
			{@const key = folderKey(folder.id)}
			{@const can = selectable(key)}
			{@const isSel = selected.has(key)}
			{@const items = folderMenu(folder)}
			<li
				class={[
					'group relative flex h-14 items-center gap-2 rounded-card border bg-surface pr-1 pl-3 transition-colors duration-150',
					'has-[a.tile-link:focus-visible]:outline-2 has-[a.tile-link:focus-visible]:outline-offset-2 has-[a.tile-link:focus-visible]:outline-accent',
					isSel ? 'border-accent bg-accent-soft' : 'border-line hover:border-faint/50'
				]}
				{@attach longpress(() => ontoggle(key), can)}
			>
				{#if can && (selecting || isSel)}
					<span class="relative z-10 flex">
						<Checkbox
							checked={isSel}
							aria-label="Select {folder.name}"
							onCheckedChange={() => ontoggle(key)}
						/>
					</span>
				{:else}
					<FolderIcon
						size={18}
						strokeWidth={1.75}
						class="shrink-0 fill-accent/20 text-accent"
						aria-hidden="true"
					/>
				{/if}
				<a
					href={href(folder.id)}
					class="tile-link min-w-0 flex-1 truncate text-base font-medium outline-none after:absolute after:inset-0 after:content-['']"
					title={folder.name}
					onclick={(e) => {
						if (selecting && can) {
							e.preventDefault();
							ontoggle(key);
						}
					}}
				>
					{folder.name}
				</a>
				{#if items.length}
					<span class="relative z-10">
						<Menu label="Options for {folder.name}" {items} />
					</span>
				{/if}
			</li>
		{/each}
	</ul>
{/if}

{#if files.length}
	<ul class={[gridClass, folders.length && 'mt-5']}>
		{#each files as file (file.id)}
			{@const key = fileKey(file.id)}
			{@const can = selectable(key)}
			{@const isSel = selected.has(key)}
			{@const items = fileMenu(file)}
			{@const where = locate?.(file)}
			<li
				class={[
					'group relative flex flex-col overflow-hidden rounded-card border bg-surface transition-colors duration-150',
					'has-[button.card-main:focus-visible]:outline-2 has-[button.card-main:focus-visible]:outline-offset-2 has-[button.card-main:focus-visible]:outline-accent',
					isSel ? 'border-accent ring-1 ring-accent' : 'border-line hover:border-faint/50',
					highlight === key && 'animate-pop-in ring-2 ring-accent'
				]}
				{@attach longpress(() => ontoggle(key), can)}
				{@attach highlight === key ? scrollTo : undefined}
			>
				<div class="relative">
					<FileThumb {file} duration class="aspect-video" />
					<div class="absolute top-1.5 left-1.5 flex max-w-[calc(100%-12px)] items-center gap-1">
						{#if can}
							<span
								class={[
									'relative z-10 flex rounded-[6px] bg-black/40 p-0.5 backdrop-blur-sm transition-opacity duration-150',
									selecting || isSel
										? 'opacity-100'
										: 'opacity-0 group-focus-within:opacity-100 group-hover:opacity-100 pointer-coarse:hidden'
								]}
							>
								<Checkbox
									checked={isSel}
									aria-label="Select {file.name}"
									onCheckedChange={() => ontoggle(key)}
								/>
							</span>
						{/if}
						{#if file.status !== 'ready' || file.compat === 'transcode'}
							<!-- Opaque backing keeps the badge legible on any thumbnail. -->
							<span class="relative z-10 inline-flex min-w-0 rounded-full bg-surface shadow-sm">
								<FileBadges {file} class="min-w-0" />
							</span>
						{/if}
						{#if file.subtitles?.length}
							<span class="relative z-10 inline-flex rounded-full bg-surface shadow-sm">
								<CcBadge {file} />
							</span>
						{/if}
					</div>
				</div>
				<div class="flex items-start gap-1 py-2 pr-1 pl-3">
					<div class="flex min-w-0 flex-1 flex-col gap-0.5">
						<button
							type="button"
							class="card-main line-clamp-2 text-left text-base leading-5 font-medium break-words outline-none after:absolute after:inset-0 after:content-['']"
							title={file.name}
							onclick={() => (selecting && can ? ontoggle(key) : onopen(file))}
						>
							{file.name}
						</button>
						<p class="truncate text-sm text-muted tabular">
							{formatBytes(file.size)}{#if where}<span class="text-faint"> · {where}</span>{/if}
						</p>
					</div>
					{#if items.length}
						<span class="relative z-10 -mt-1">
							<Menu label="Options for {file.name}" {items} />
						</span>
					{/if}
				</div>
			</li>
		{/each}
	</ul>
{/if}
