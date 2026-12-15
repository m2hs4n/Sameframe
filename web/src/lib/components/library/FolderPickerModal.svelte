<script lang="ts">
	import FolderPlus from '@lucide/svelte/icons/folder-plus';
	import { errorMessage, library } from '#lib/api';
	import { Button, ErrorState, Modal, Skeleton } from '#lib/ui';
	import { session } from '#lib/session.svelte.ts';
	import { folderTree } from './folders.svelte';
	import FolderTree from './FolderTree.svelte';
	import { descendantIds, folderLabel } from './library';
	import NameModal from './NameModal.svelte';

	type Props = {
		open?: boolean;
		title: string;
		description?: string;
		confirmLabel: string;
		/** Initially selected folder. */
		initial?: string | null;
		/** Folders being moved: they and their descendants can't be chosen. */
		moving?: string[];
		/** Where the items already are; choosing it again is a no-op. */
		current?: string | null | undefined;
		/** May be async; errors are shown in the dialog. */
		onconfirm: (folderId: string | null) => unknown;
	};
	let {
		open = $bindable(false),
		title,
		description,
		confirmLabel,
		initial = null,
		moving = [],
		current = undefined,
		onconfirm
	}: Props = $props();

	let value = $state<string | null>(null);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let newOpen = $state(false);

	$effect(() => {
		if (!open) return;
		value = initial;
		error = null;
		busy = false;
		void folderTree.load(true);
	});

	const folders = $derived(folderTree.folders ?? []);
	const disabled = $derived(descendantIds(folders, moving));
	const same = $derived(current !== undefined && value === current);

	async function confirm() {
		if (busy || same || (value !== null && disabled.has(value))) return;
		busy = true;
		error = null;
		try {
			await onconfirm(value);
			open = false;
		} catch (e) {
			error = errorMessage(e);
		} finally {
			busy = false;
		}
	}

	async function createFolder(name: string) {
		const folder = await library.createFolder({ name, parentId: value });
		folderTree.upsert(folder);
		value = folder.id;
	}
</script>

<Modal bind:open {title} {description} size="md" dismissible={!busy}>
	<div class="flex flex-col gap-3">
		<div class="-mx-2 min-h-48 sm:max-h-[50dvh] sm:overflow-y-auto">
			{#if folderTree.folders}
				<FolderTree
					{folders}
					{value}
					{disabled}
					disabledHint="A folder can’t go inside itself"
					onselect={(id) => (value = id)}
				/>
			{:else if folderTree.error}
				<ErrorState
					compact
					title="Couldn’t load folders"
					message={folderTree.error}
					onRetry={() => folderTree.load(true)}
				/>
			{:else}
				<div class="flex flex-col gap-2 px-2" aria-busy="true" aria-label="Loading folders">
					{#each [0, 1, 2, 3] as i (i)}
						<Skeleton class="h-8 {i % 2 ? 'ml-8 w-1/2' : 'w-2/3'}" rounded="control" />
					{/each}
				</div>
			{/if}
		</div>
		<p class="truncate text-sm text-muted">
			{#if same}
				Already in <span class="text-text">{folderLabel(folders, value)}</span>
			{:else}
				To <span class="font-medium text-text">{folderLabel(folders, value)}</span>
			{/if}
		</p>
		{#if error}<p class="text-sm text-danger" role="alert">{error}</p>{/if}
	</div>
	{#snippet footer()}
		{#if session.can('upload')}
			<Button variant="ghost" icon={FolderPlus} class="sm:mr-auto" onclick={() => (newOpen = true)}>
				New folder
			</Button>
		{/if}
		<Button variant="ghost" onclick={() => (open = false)} disabled={busy}>Cancel</Button>
		<Button variant="primary" loading={busy} disabled={same} onclick={confirm}>
			{confirmLabel}
		</Button>
	{/snippet}
</Modal>

<NameModal
	bind:open={newOpen}
	title="New folder in {folderLabel(folders, value)}"
	confirmLabel="Create folder"
	placeholder="Movies"
	onsubmit={createFolder}
/>
