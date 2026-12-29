<script lang="ts">
	/**
	 * Library picker for the room (DESIGN §6.6.4): browse folders or search, pick a `ready`
	 * file, then Play now / Add to queue. Self-contained (compact cousin of the library page).
	 */
	import ChevronRight from '@lucide/svelte/icons/chevron-right';
	import Folder from '@lucide/svelte/icons/folder';
	import FolderOpen from '@lucide/svelte/icons/folder-open';
	import ListPlus from '@lucide/svelte/icons/list-plus';
	import Play from '@lucide/svelte/icons/play';
	import Search from '@lucide/svelte/icons/search';
	import {
		errorMessage,
		library,
		type Folder as FolderT,
		type LibraryFile,
		type QueueAddMode
	} from '#lib/api';
	import { Badge, Button, EmptyState, ErrorState, Input, Modal, Skeleton } from '#lib/ui';
	import { formatBytes, formatDuration } from '#lib/format.ts';
	import MediaThumb from './MediaThumb.svelte';

	type Props = {
		open: boolean;
		/** Something is playing → "Add to queue" is the primary action. */
		busyRoom: boolean;
		onPick: (file: LibraryFile, mode: QueueAddMode) => void;
		/** One button with this label instead of "Play now" / "Add to queue" (outside a room). */
		choose?: string;
	};
	let { open = $bindable(false), busyRoom, onPick, choose }: Props = $props();

	let folderId = $state<string | null>(null);
	let breadcrumbs = $state<FolderT[]>([]);
	let folders = $state<FolderT[]>([]);
	let files = $state<LibraryFile[]>([]);
	let loading = $state(false);
	let error = $state<string | null>(null);
	let query = $state('');
	let selected = $state<LibraryFile | null>(null);
	let ctrl: AbortController | null = null;

	const searching = $derived(query.trim().length >= 2);

	async function load() {
		ctrl?.abort();
		const c = (ctrl = new AbortController());
		loading = true;
		error = null;
		try {
			if (searching) {
				const res = await library.searchLibrary(query.trim(), undefined, c.signal);
				if (c.signal.aborted) return;
				folders = [];
				files = res;
			} else {
				const res = await library.listFolder(folderId, c.signal);
				if (c.signal.aborted) return;
				breadcrumbs = res.breadcrumbs;
				folders = res.folders;
				files = res.files;
			}
		} catch (e) {
			if (!c.signal.aborted) error = errorMessage(e, 'Couldn’t load the library.');
		} finally {
			if (ctrl === c) loading = false;
		}
	}

	// Reload when opened, when navigating folders and (debounced) when searching.
	$effect(() => {
		if (!open) return;
		void folderId;
		const q = query;
		const t = setTimeout(() => void load(), q ? 250 : 0);
		return () => clearTimeout(t);
	});

	$effect(() => {
		if (!open) {
			selected = null;
			ctrl?.abort();
		}
	});

	function enter(id: string | null) {
		folderId = id;
		query = '';
		selected = null;
	}

	function pick(mode: QueueAddMode) {
		if (!selected) return;
		onPick(selected, mode);
		open = false;
	}

	const playable = (f: LibraryFile) => f.status === 'ready';
</script>

<Modal bind:open title="Pick from the library" size="lg" class="sm:h-[min(640px,85dvh)]">
	<div class="flex min-h-0 flex-col gap-3" data-testid="library-picker">
		<Input
			bind:value={query}
			icon={Search}
			type="search"
			placeholder="Search the library"
			aria-label="Search the library"
			autocomplete="off"
		/>

		{#if !searching}
			<nav aria-label="Folder path" class="flex min-w-0 items-center gap-1 text-sm text-muted">
				<button
					type="button"
					class="shrink-0 rounded px-1 py-0.5 hover:bg-surface-2 hover:text-text"
					onclick={() => enter(null)}
				>
					Library
				</button>
				{#each breadcrumbs as b (b.id)}
					<ChevronRight size={14} class="shrink-0 text-faint" aria-hidden="true" />
					<button
						type="button"
						class="min-w-0 truncate rounded px-1 py-0.5 hover:bg-surface-2 hover:text-text"
						onclick={() => enter(b.id)}
					>
						{b.name}
					</button>
				{/each}
			</nav>
		{/if}

		{#if error}
			<ErrorState title="Couldn’t load the library" message={error} onRetry={load} />
		{:else if loading && folders.length === 0 && files.length === 0}
			<ul class="flex flex-col gap-2" aria-busy="true" aria-label="Loading">
				{#each [0, 1, 2, 3] as i (i)}
					<li class="flex items-center gap-3">
						<Skeleton class="aspect-video w-20" /><Skeleton class="h-4 flex-1" />
					</li>
				{/each}
			</ul>
		{:else if folders.length === 0 && files.length === 0}
			<EmptyState
				compact
				icon={searching ? Search : FolderOpen}
				title={searching ? 'Nothing matches your search.' : 'This folder is empty.'}
			/>
		{:else}
			<ul class="-mx-2 flex flex-col" role="listbox" aria-label="Files">
				{#each folders as f (f.id)}
					<li>
						<button
							type="button"
							class="flex h-12 w-full items-center gap-3 rounded-control px-2 text-left hover:bg-surface-2"
							onclick={() => enter(f.id)}
						>
							<span class="flex w-20 justify-center text-accent">
								<Folder size={20} strokeWidth={1.75} aria-hidden="true" />
							</span>
							<span class="flex-1 truncate font-medium">{f.name}</span>
							<ChevronRight size={16} class="text-faint" aria-hidden="true" />
						</button>
					</li>
				{/each}
				{#each files as f (f.id)}
					{@const ok = playable(f)}
					<li role="option" aria-selected={selected?.id === f.id} aria-disabled={!ok}>
						<button
							type="button"
							disabled={!ok}
							class={[
								'flex w-full items-center gap-3 rounded-control px-2 py-1.5 text-left',
								ok ? 'hover:bg-surface-2' : 'cursor-not-allowed opacity-60',
								selected?.id === f.id && 'bg-accent-soft ring-1 ring-accent/50 hover:bg-accent-soft'
							]}
							onclick={() => (selected = f)}
							ondblclick={() => {
								selected = f;
								pick(busyRoom ? 'last' : 'now');
							}}
						>
							<MediaThumb
								thumbnail={f.thumbnail}
								kind={f.kind}
								duration={f.duration}
								class="w-20"
							/>
							<span class="min-w-0 flex-1">
								<span class="block truncate font-medium" title={f.name}>{f.name}</span>
								<span class="flex items-center gap-2 text-sm text-muted">
									<span class="tabular">{formatBytes(f.size)}</span>
									{#if f.duration != null}<span class="tabular">
											{formatDuration(f.duration)}
										</span>{/if}
									{#if f.status === 'processing'}
										<Badge shimmer>Processing…</Badge>
									{:else if f.status === 'failed'}
										<Badge tone="danger">Failed</Badge>
									{:else if f.compat === 'transcode'}
										<Badge tone="warn">Needs conversion</Badge>
									{/if}
								</span>
							</span>
						</button>
					</li>
				{/each}
			</ul>
		{/if}
	</div>

	{#snippet footer()}
		<Button variant="ghost" onclick={() => (open = false)}>Cancel</Button>
		{#if choose}
			<Button variant="primary" disabled={!selected} onclick={() => pick('now')}>{choose}</Button>
		{:else}
			<Button
				icon={ListPlus}
				variant={busyRoom ? 'primary' : 'secondary'}
				disabled={!selected}
				onclick={() => pick('last')}
			>
				Add to queue
			</Button>
			<Button
				icon={Play}
				variant={busyRoom ? 'secondary' : 'primary'}
				disabled={!selected}
				onclick={() => pick('now')}
			>
				Play now
			</Button>
		{/if}
	{/snippet}
</Modal>
