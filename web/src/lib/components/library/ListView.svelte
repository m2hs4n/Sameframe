<script lang="ts">
	import ArrowDown from '@lucide/svelte/icons/arrow-down';
	import ArrowUp from '@lucide/svelte/icons/arrow-up';
	import FolderIcon from '@lucide/svelte/icons/folder';
	import { Avatar, Checkbox, Menu, Time } from '#lib/ui';
	import { formatBytes, formatDuration } from '#lib/format.ts';
	import CcBadge from './CcBadge.svelte';
	import FileBadges from './FileBadges.svelte';
	import FileThumb from './FileThumb.svelte';
	import { typeLabel, type SortKey } from './library';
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
		locate,
		sort,
		onsort
	}: ViewProps = $props();

	const keys = $derived([
		...folders.map((f) => folderKey(f.id)),
		...files.map((f) => fileKey(f.id))
	]);
	const selectableKeys = $derived(keys.filter(selectable));
	const allSelected = $derived(
		selectableKeys.length > 0 && selectableKeys.every((k) => selected.has(k))
	);
	const someSelected = $derived(!allSelected && selectableKeys.some((k) => selected.has(k)));
	const anySelectable = $derived(selectableKeys.length > 0);

	function toggleAll() {
		const target = !allSelected;
		for (const k of selectableKeys) if (selected.has(k) !== target) ontoggle(k);
	}

	function ariaSort(key: SortKey) {
		return sort.key === key ? (sort.dir === 'asc' ? 'ascending' : 'descending') : undefined;
	}

	function scrollTo(node: HTMLElement) {
		node.scrollIntoView({ block: 'center' });
	}

	const href = (id: string) => `/library/${encodeURIComponent(id)}`;
	const th = 'h-10 px-3 text-left text-sm font-medium text-muted whitespace-nowrap';
	const td = 'px-3 py-2 align-middle';
</script>

{#snippet sortHeader(key: SortKey, label: string, klass = '')}
	<th scope="col" class={[th, klass]} aria-sort={ariaSort(key)}>
		<button
			type="button"
			class={[
				'-mx-2 inline-flex h-8 items-center gap-1 rounded-control px-2 hover:bg-surface-2 hover:text-text',
				sort.key === key && 'text-text'
			]}
			onclick={() => onsort(key)}
		>
			{label}
			{#if sort.key === key}
				{#if sort.dir === 'asc'}
					<ArrowUp size={14} strokeWidth={2} aria-hidden="true" />
				{:else}
					<ArrowDown size={14} strokeWidth={2} aria-hidden="true" />
				{/if}
			{/if}
		</button>
	</th>
{/snippet}

<div
	class="-mx-4 overflow-hidden border-y border-line bg-surface sm:mx-0 sm:rounded-card sm:border"
>
	<table class="w-full table-fixed border-collapse text-base">
		<colgroup>
			<col class={anySelectable ? 'w-11 sm:w-12' : 'w-1 sm:w-3'} />
			<col />
			<col class="hidden w-24 md:table-column" />
			<col class="hidden w-24 sm:table-column" />
			<col class="hidden w-20 lg:table-column" />
			<col class="hidden w-44 lg:table-column" />
			<col class="hidden w-32 md:table-column" />
			<col class="w-12" />
		</colgroup>
		<thead class="border-b border-line">
			<tr>
				<th scope="col" class={['h-10', anySelectable && 'pl-3 sm:pl-4']}>
					{#if anySelectable}
						<Checkbox
							checked={allSelected}
							indeterminate={someSelected}
							aria-label={allSelected ? 'Deselect all' : 'Select all'}
							onCheckedChange={toggleAll}
						/>
					{/if}
				</th>
				{@render sortHeader('name', 'Name')}
				<th scope="col" class={[th, 'hidden md:table-cell']}>Duration</th>
				{@render sortHeader('size', 'Size', 'hidden sm:table-cell')}
				<th scope="col" class={[th, 'hidden lg:table-cell']}>Type</th>
				<th scope="col" class={[th, 'hidden lg:table-cell']}>Added by</th>
				{@render sortHeader('date', 'Added', 'hidden md:table-cell')}
				<th scope="col" class={th}><span class="sr-only">Actions</span></th>
			</tr>
		</thead>
		<tbody class="divide-y divide-line">
			{#each folders as folder (folder.id)}
				{@const key = folderKey(folder.id)}
				{@const can = selectable(key)}
				{@const isSel = selected.has(key)}
				{@const items = folderMenu(folder)}
				<tr
					class={[
						'group relative transition-colors duration-100',
						isSel ? 'bg-accent-soft' : 'hover:bg-surface-2/60'
					]}
				>
					<td class={['relative z-10', anySelectable && 'pl-3 sm:pl-4']}>
						{#if can}
							<Checkbox
								checked={isSel}
								aria-label="Select {folder.name}"
								onCheckedChange={() => ontoggle(key)}
							/>
						{/if}
					</td>
					<td class={[td, 'max-w-0']}>
						<a
							href={href(folder.id)}
							class="flex min-h-10 min-w-0 items-center gap-3 font-medium outline-none after:absolute after:inset-0 after:content-[''] focus-visible:after:outline-2 focus-visible:after:-outline-offset-2 focus-visible:after:outline-accent"
							title={folder.name}
						>
							<span
								class="flex h-9 w-14 shrink-0 items-center justify-center rounded-[6px] bg-accent-soft sm:h-8 sm:w-10"
							>
								<FolderIcon
									size={18}
									strokeWidth={1.75}
									class="fill-accent/20 text-accent"
									aria-hidden="true"
								/>
							</span>
							<span class="truncate">{folder.name}</span>
						</a>
					</td>
					<td class={[td, 'hidden text-faint md:table-cell']}>–</td>
					<td class={[td, 'hidden text-faint sm:table-cell']}>–</td>
					<td class={[td, 'hidden text-muted lg:table-cell']}>Folder</td>
					<td class={[td, 'hidden lg:table-cell']}>
						{#if folder.createdBy}
							<span class="flex min-w-0 items-center gap-2 text-muted">
								<Avatar
									name={folder.createdBy.name}
									color={folder.createdBy.avatarColor}
									size="xs"
									decorative
								/>
								<span class="truncate">{folder.createdBy.name}</span>
							</span>
						{/if}
					</td>
					<td class={[td, 'relative z-10 hidden text-muted md:table-cell']}>
						<Time ts={folder.createdAt} />
					</td>
					<td class="relative z-10 pr-2 text-right">
						{#if items.length}<Menu label="Options for {folder.name}" {items} />{/if}
					</td>
				</tr>
			{/each}
			{#each files as file (file.id)}
				{@const key = fileKey(file.id)}
				{@const can = selectable(key)}
				{@const isSel = selected.has(key)}
				{@const items = fileMenu(file)}
				{@const where = locate?.(file)}
				<tr
					class={[
						'group relative transition-colors duration-100',
						isSel ? 'bg-accent-soft' : 'hover:bg-surface-2/60',
						highlight === key && 'bg-accent-soft'
					]}
					{@attach highlight === key ? scrollTo : undefined}
				>
					<td class={['relative z-10', anySelectable && 'pl-3 sm:pl-4']}>
						{#if can}
							<Checkbox
								checked={isSel}
								aria-label="Select {file.name}"
								onCheckedChange={() => ontoggle(key)}
							/>
						{/if}
					</td>
					<td class={[td, 'max-w-0']}>
						<div class="flex min-h-10 min-w-0 items-center gap-3">
							<FileThumb
								{file}
								iconSize={16}
								class="h-9 w-14 shrink-0 rounded-[6px] sm:h-8 sm:w-10"
							/>
							<div class="flex min-w-0 flex-1 flex-col">
								<div class="flex min-w-0 items-center gap-2">
									<button
										type="button"
										class="min-w-0 truncate text-left font-medium outline-none after:absolute after:inset-0 after:content-[''] focus-visible:after:outline-2 focus-visible:after:-outline-offset-2 focus-visible:after:outline-accent"
										title={file.name}
										onclick={() => onopen(file)}
									>
										{file.name}
									</button>
									<FileBadges {file} class="relative z-10 min-w-0 max-sm:hidden" />
									<CcBadge {file} class="relative z-10 shrink-0 max-sm:hidden" />
								</div>
								<!-- Phone: the hidden columns, condensed. -->
								<p class="truncate text-sm text-muted tabular sm:hidden">
									<FileBadges {file} class="relative z-10 mr-1 align-middle" />
									<CcBadge {file} class="relative z-10 mr-1 align-middle" />
									{formatDuration(file.duration)} · {formatBytes(file.size)}
								</p>
								{#if where}
									<p class="truncate text-sm text-faint">{where}</p>
								{/if}
							</div>
						</div>
					</td>
					<td class={[td, 'hidden text-muted tabular md:table-cell']}>
						{file.duration != null ? formatDuration(file.duration) : '–'}
					</td>
					<td class={[td, 'hidden text-muted tabular sm:table-cell']}>{formatBytes(file.size)}</td>
					<td class={[td, 'hidden text-muted lg:table-cell']}>{typeLabel(file)}</td>
					<td class={[td, 'hidden lg:table-cell']}>
						{#if file.owner}
							<span class="flex min-w-0 items-center gap-2 text-muted">
								<Avatar
									name={file.owner.name}
									color={file.owner.avatarColor}
									size="xs"
									decorative
								/>
								<span class="truncate">{file.owner.name}</span>
							</span>
						{/if}
					</td>
					<td class={[td, 'relative z-10 hidden text-muted md:table-cell']}>
						<Time ts={file.createdAt} />
					</td>
					<td class="relative z-10 pr-2 text-right">
						{#if items.length}<Menu label="Options for {file.name}" {items} />{/if}
					</td>
				</tr>
			{/each}
		</tbody>
	</table>
</div>
