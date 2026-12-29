<script lang="ts">
	import { site } from '#lib/site.svelte.ts';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { untrack } from 'svelte';
	import { MediaQuery, SvelteSet } from 'svelte/reactivity';
	import ArrowUpDown from '@lucide/svelte/icons/arrow-up-down';
	import Download from '@lucide/svelte/icons/download';
	import Eye from '@lucide/svelte/icons/eye';
	import FolderInput from '@lucide/svelte/icons/folder-input';
	import FolderOpen from '@lucide/svelte/icons/folder-open';
	import FolderPlus from '@lucide/svelte/icons/folder-plus';
	import LayoutGrid from '@lucide/svelte/icons/layout-grid';
	import Link from '@lucide/svelte/icons/link';
	import List from '@lucide/svelte/icons/list';
	import Pencil from '@lucide/svelte/icons/pencil';
	import Search from '@lucide/svelte/icons/search';
	import SearchX from '@lucide/svelte/icons/search-x';
	import Trash2 from '@lucide/svelte/icons/trash-2';
	import Tv from '@lucide/svelte/icons/tv';
	import Upload from '@lucide/svelte/icons/upload';
	import Wand from '@lucide/svelte/icons/wand-sparkles';
	import X from '@lucide/svelte/icons/x';
	import {
		errorMessage,
		events,
		isApiError,
		library,
		type Folder,
		type LibraryFile,
		type LibraryListing
	} from '#lib/api';
	import {
		Button,
		Checkbox,
		ConfirmDialog,
		EmptyState,
		ErrorState,
		Input,
		Menu,
		Segmented,
		Skeleton,
		toast,
		type MenuEntry,
		type MenuTriggerProps
	} from '#lib/ui';
	import { plural } from '#lib/format.ts';
	import { session } from '#lib/session.svelte.ts';
	import { account } from '#lib/account.svelte.ts';
	import { storageState } from '#lib/billing/storage.ts';
	import { notifyError, PLANS_HREF } from '#lib/plan-required.ts';
	import { uploads } from '#lib/upload/uploads.svelte.ts';
	import AddDownloadModal from '#lib/components/downloads/AddDownloadModal.svelte';
	import Breadcrumbs from './Breadcrumbs.svelte';
	import DropOverlay from './DropOverlay.svelte';
	import FolderPickerModal from './FolderPickerModal.svelte';
	import { folderTree } from './folders.svelte';
	import GridView from './GridView.svelte';
	import {
		canManageFile,
		canManageFolder,
		defaultDir,
		droppedFiles,
		folderLabel,
		isFileDrag,
		sortFiles,
		sortFolders,
		type Sort,
		type SortKey
	} from './library';
	import ListView from './ListView.svelte';
	import NameModal from './NameModal.svelte';
	import PreviewModal from './PreviewModal.svelte';
	import { fileKey, folderKey } from './types';
	import StorageHeader from './StorageHeader.svelte';
	import WatchInRoomModal from './WatchInRoomModal.svelte';

	let { folderId }: { folderId: string | null } = $props();

	const user = $derived(session.user);
	const canUpload = $derived(session.can('upload'));
	const canDownload = $derived(session.can('download'));
	/** Production: what the plan's storage still allows (PRODUCTION §12.3). */
	const storage = $derived(storageState(site.production ? account.data : null));
	const noUpload = $derived(
		storage.reason ??
			(canUpload
				? null
				: site.production
					? 'Adding files needs a plan with storage.'
					: 'Your account can’t upload files. Ask an administrator.')
	);
	// A full storage still takes folders: they need no space.
	const noFolder = $derived(canUpload ? null : noUpload);

	$effect(() => {
		const id = user?.id;
		if (site.production && id) untrack(() => void account.ensure(id).then(() => usageChanged()));
		return () => clearTimeout(usageTimer);
	});
	let usageTimer: ReturnType<typeof setTimeout> | undefined;
	/** Something was added or removed: read the usage again (several events → one request). */
	function usageChanged() {
		if (!site.production || session.isAdmin) return;
		clearTimeout(usageTimer);
		usageTimer = setTimeout(() => void account.refresh(), 500);
	}
	// Open uploads count too: starting, finishing or cancelling one changes the figure.
	const uploadCount = $derived(`${uploads.summary.count}/${uploads.summary.active}`);
	$effect(() => {
		void uploadCount;
		untrack(usageChanged);
	});

	/* ------------------------------------------------------------ listing ---------- */

	let listing = $state<LibraryListing | null>(null);
	let loadError = $state<{ message: string; notFound: boolean } | null>(null);
	let ctl: AbortController | null = null;

	async function load(silent = false) {
		const id = folderId;
		ctl?.abort();
		const c = new AbortController();
		ctl = c;
		if (!silent) {
			listing = null;
			loadError = null;
		}
		try {
			const res = await library.listFolder(id, c.signal);
			if (c.signal.aborted) return;
			listing = res;
			loadError = null;
		} catch (e) {
			if (c.signal.aborted || (isApiError(e) && e.code === 'aborted')) return;
			const notFound = isApiError(e) && e.status === 404;
			// Background refreshes keep showing what we have unless the folder is gone.
			if (silent && listing && !notFound) return;
			listing = null;
			loadError = { message: errorMessage(e), notFound };
		}
	}

	// (Re)load whenever the folder changes; selection and search belong to one folder.
	$effect(() => {
		void folderId;
		untrack(() => {
			selected.clear();
			query = '';
			void load();
		});
		return () => ctl?.abort();
	});

	const current = $derived(listing?.folder ?? null);
	const currentName = $derived(current?.name ?? 'Library');
	const crumbs = $derived(listing?.breadcrumbs ?? []);

	/* ------------------------------------------------------------ search ----------- */

	let query = $state('');
	const term = $derived(query.trim());
	const searching = $derived(term.length >= 2);
	let results = $state<LibraryFile[] | null>(null);
	let searchError = $state<string | null>(null);
	let searchTick = $state(0);

	$effect(() => {
		const q = term;
		void searchTick;
		if (q.length < 2) {
			results = null;
			searchError = null;
			return;
		}
		const c = new AbortController();
		const t = setTimeout(() => {
			library
				.searchLibrary(q, undefined, c.signal)
				.then((found) => {
					if (c.signal.aborted) return;
					results = found;
					searchError = null;
				})
				.catch((e: unknown) => {
					if (!c.signal.aborted) searchError = errorMessage(e);
				});
		}, 250);
		return () => {
			clearTimeout(t);
			c.abort();
		};
	});

	$effect(() => {
		if (searching) void folderTree.load();
	});
	const locate = (f: LibraryFile) =>
		folderTree.folders ? folderLabel(folderTree.folders, f.folderId) : null;

	/* ------------------------------------------------------------ view & sort ------ */

	const VIEW_KEY = 'sameframe.library.view';
	const SORT_KEY = 'sameframe.library.sort';
	const phone = new MediaQuery('max-width: 767.98px', false);

	function readPref<T>(key: string, ok: (v: unknown) => v is T): T | null {
		try {
			const raw = localStorage.getItem(key);
			const v: unknown = raw ? JSON.parse(raw) : null;
			return ok(v) ? v : null;
		} catch {
			return null;
		}
	}
	const isView = (v: unknown): v is 'grid' | 'list' => v === 'grid' || v === 'list';
	const isSort = (v: unknown): v is Sort =>
		!!v &&
		typeof v === 'object' &&
		['name', 'size', 'date'].includes((v as Sort).key) &&
		['asc', 'desc'].includes((v as Sort).dir);

	let viewPref = $state<'grid' | 'list' | null>(readPref(VIEW_KEY, isView));
	const view = $derived(viewPref ?? (phone.current ? 'grid' : 'list'));
	let sort = $state<Sort>(readPref(SORT_KEY, isSort) ?? { key: 'name', dir: 'asc' });

	function setView(v: 'grid' | 'list') {
		viewPref = v;
		localStorage.setItem(VIEW_KEY, JSON.stringify(v));
	}
	function setSort(next: Sort) {
		sort = next;
		localStorage.setItem(SORT_KEY, JSON.stringify(next));
	}
	function sortBy(key: SortKey) {
		setSort(
			sort.key === key
				? { key, dir: sort.dir === 'asc' ? 'desc' : 'asc' }
				: { key, dir: defaultDir(key) }
		);
	}

	const folders = $derived(searching ? [] : sortFolders(listing?.folders ?? [], sort));
	const files = $derived(sortFiles((searching ? results : listing?.files) ?? [], sort));
	const ready = $derived(searching ? results !== null : listing !== null);

	const sortItems = $derived<MenuEntry[]>([
		{ heading: 'Sort by' },
		...(
			[
				['name', 'Name'],
				['size', 'Size'],
				['date', 'Date added']
			] as const
		).map(([key, label]) => ({
			label,
			checked: sort.key === key,
			onSelect: () => setSort({ key, dir: sort.key === key ? sort.dir : defaultDir(key) })
		})),
		{ separator: true },
		{
			label:
				sort.key === 'name' ? 'A → Z' : sort.key === 'size' ? 'Smallest first' : 'Oldest first',
			checked: sort.dir === 'asc',
			onSelect: () => setSort({ ...sort, dir: 'asc' })
		},
		{
			label: sort.key === 'name' ? 'Z → A' : sort.key === 'size' ? 'Largest first' : 'Newest first',
			checked: sort.dir === 'desc',
			onSelect: () => setSort({ ...sort, dir: 'desc' })
		}
	]);

	/* ------------------------------------------------------------ selection -------- */

	const selected = new SvelteSet<string>();
	const folderById = $derived(new Map(folders.map((f) => [folderKey(f.id), f])));
	const fileById = $derived(new Map(files.map((f) => [fileKey(f.id), f])));

	function selectable(key: string): boolean {
		const d = folderById.get(key);
		if (d) return canManageFolder(user, d);
		const f = fileById.get(key);
		return !!f && canManageFile(user, f);
	}

	function toggle(key: string) {
		if (selected.has(key)) selected.delete(key);
		else if (selectable(key)) selected.add(key);
	}

	// Drop selected keys whose items left the view (deleted, moved, search changed).
	$effect(() => {
		for (const k of selected) if (!folderById.has(k) && !fileById.has(k)) selected.delete(k);
	});

	type Item = { kind: 'folder'; folder: Folder } | { kind: 'file'; file: LibraryFile };
	const selectedItems = $derived<Item[]>(
		[...selected]
			.map((k): Item | null => {
				const d = folderById.get(k);
				if (d) return { kind: 'folder', folder: d };
				const f = fileById.get(k);
				return f ? { kind: 'file', file: f } : null;
			})
			.filter((x): x is Item => x !== null)
	);
	const itemName = (i: Item) => (i.kind === 'folder' ? i.folder.name : i.file.name);

	/* ------------------------------------------------------------ live updates ----- */

	function upsertFile(file: LibraryFile) {
		if (listing) {
			const here = file.folderId === folderId;
			const i = listing.files.findIndex((f) => f.id === file.id);
			if (here && i === -1) listing.files = [...listing.files, file];
			else if (here) listing.files[i] = file;
			else if (i !== -1) listing.files = listing.files.filter((f) => f.id !== file.id);
		}
		if (results) {
			const i = results.findIndex((f) => f.id === file.id);
			if (i !== -1) results[i] = file;
		}
		if (preview?.id === file.id) preview = file;
	}

	function dropFile(id: string) {
		if (listing) listing.files = listing.files.filter((f) => f.id !== id);
		if (results) results = results.filter((f) => f.id !== id);
	}

	let refreshTimer: ReturnType<typeof setTimeout> | null = null;
	function refreshSoon() {
		if (refreshTimer) clearTimeout(refreshTimer);
		refreshTimer = setTimeout(() => {
			refreshTimer = null;
			void load(true);
			if (searching) searchTick++;
		}, 250);
	}

	$effect(() => {
		const offs = [
			events.on('file', (f) => {
				upsertFile(f);
				usageChanged();
			}),
			events.on('file.removed', ({ id }) => {
				dropFile(id);
				usageChanged();
			}),
			events.on('folder', ({ parentId }) => {
				// Our listing, or a folder on our path (renamed / deleted), changed.
				const path = new Set<string | null>([null, ...crumbs.map((c) => c.id)]);
				if (parentId === folderId || path.has(parentId)) refreshSoon();
			}),
			events.onOpen(({ reconnected }) => {
				if (reconnected) refreshSoon();
			}),
			uploads.onUploaded(upsertFile)
		];
		return () => {
			for (const off of offs) off();
			if (refreshTimer) clearTimeout(refreshTimer);
		};
	});

	/* ------------------------------------------------------------ highlight -------- */

	let highlight = $state<string | null>(null);
	$effect(() => {
		const id = page.url.searchParams.get('file');
		highlight = id ? fileKey(id) : null;
		if (!id) return;
		const t = setTimeout(() => (highlight = null), 4000);
		return () => clearTimeout(t);
	});

	/* ------------------------------------------------------------ uploads ---------- */

	let picker = $state<HTMLInputElement | null>(null);

	function showStorageNotice() {
		toast.info(storage.reason ?? '', {
			action: { label: 'See plans', onClick: () => void goto(PLANS_HREF) }
		});
	}

	function startUpload(list: File[]) {
		if (!list.length) return;
		if (noUpload) return storage.reason ? showStorageNotice() : toast.error(noUpload);
		const { duplicates } = uploads.add(list, { id: folderId, name: currentName });
		if (duplicates.length) {
			toast.info(
				duplicates.length === 1
					? `“${duplicates[0]}” is already uploading.`
					: `${plural(duplicates.length, 'file')} are already uploading.`
			);
		}
	}

	let dragging = $state(false);
	$effect(() => {
		let depth = 0;
		const enter = (e: DragEvent) => {
			if (!isFileDrag(e)) return;
			e.preventDefault();
			depth++;
			dragging = true;
		};
		const over = (e: DragEvent) => {
			if (!isFileDrag(e)) return;
			e.preventDefault();
			if (e.dataTransfer) e.dataTransfer.dropEffect = noUpload ? 'none' : 'copy';
		};
		const leave = (e: DragEvent) => {
			if (!isFileDrag(e)) return;
			depth = Math.max(0, depth - 1);
			if (depth === 0) dragging = false;
		};
		const drop = (e: DragEvent) => {
			if (!isFileDrag(e)) return;
			e.preventDefault();
			depth = 0;
			dragging = false;
			if (e.dataTransfer && !noUpload) startUpload(droppedFiles(e.dataTransfer));
		};
		window.addEventListener('dragenter', enter);
		window.addEventListener('dragover', over);
		window.addEventListener('dragleave', leave);
		window.addEventListener('drop', drop);
		return () => {
			window.removeEventListener('dragenter', enter);
			window.removeEventListener('dragover', over);
			window.removeEventListener('dragleave', leave);
			window.removeEventListener('drop', drop);
		};
	});

	/* ------------------------------------------------------------ actions ---------- */

	let preview = $state<LibraryFile | null>(null);
	let previewOpen = $state(false);
	let watchTarget = $state<LibraryFile | null>(null);
	let watchOpen = $state(false);
	let newFolderOpen = $state(false);
	let renameTarget = $state<Item | null>(null);
	let renameOpen = $state(false);
	let moveTargets = $state<Item[]>([]);
	let moveOpen = $state(false);
	let deleteTargets = $state<Item[]>([]);
	let deleteOpen = $state(false);
	let addUrlOpen = $state(false);

	function openPreview(file: LibraryFile) {
		preview = file;
		previewOpen = true;
		if (file.folderId !== folderId && !folderTree.folders) void folderTree.load();
	}

	function openWatch(file: LibraryFile) {
		previewOpen = false;
		watchTarget = file;
		watchOpen = true;
	}

	function downloadFile(file: LibraryFile) {
		const a = document.createElement('a');
		a.href = library.fileDownloadUrl(file.id);
		a.download = file.name;
		document.body.append(a);
		a.click();
		a.remove();
	}

	async function convert(file: LibraryFile) {
		try {
			upsertFile(await library.convertFile(file.id));
			toast.info(`Converting “${file.name}”. It will play everywhere once it’s ready.`);
		} catch (e) {
			notifyError(e);
		}
	}

	async function createFolder(name: string) {
		const folder = await library.createFolder({ name, parentId: folderId });
		if (listing && !listing.folders.some((f) => f.id === folder.id)) {
			listing.folders = [...listing.folders, folder];
		}
		folderTree.upsert(folder);
		toast.success(`Created “${folder.name}”`);
	}

	async function rename(name: string) {
		const t = renameTarget;
		if (!t) return;
		if (t.kind === 'file') {
			upsertFile(await library.updateFile(t.file.id, { name }));
		} else {
			const folder = await library.updateFolder(t.folder.id, { name });
			if (listing) listing.folders = listing.folders.map((f) => (f.id === folder.id ? folder : f));
			folderTree.upsert(folder);
		}
		toast.success('Renamed');
	}

	/** Runs `fn` for every item; throws when all fail, toasts when some fail. */
	async function each(items: Item[], fn: (i: Item) => Promise<unknown>): Promise<Item[]> {
		const res = await Promise.allSettled(items.map(fn));
		const ok = items.filter((_, i) => res[i].status === 'fulfilled');
		const failed = res.filter((r): r is PromiseRejectedResult => r.status === 'rejected');
		if (failed.length && !ok.length) throw failed[0].reason;
		if (failed.length) {
			toast.error(
				`${plural(failed.length, 'item')} couldn’t be changed: ${errorMessage(failed[0].reason)}`
			);
		}
		return ok;
	}

	function removeLocal(items: Item[]) {
		if (!listing) return;
		const ids = new Set(items.map((i) => (i.kind === 'folder' ? i.folder.id : i.file.id)));
		listing.folders = listing.folders.filter((f) => !ids.has(f.id));
		listing.files = listing.files.filter((f) => !ids.has(f.id));
		if (results) results = results.filter((f) => !ids.has(f.id));
		for (const id of ids) {
			selected.delete(folderKey(id));
			selected.delete(fileKey(id));
		}
	}

	async function move(target: string | null) {
		const items = moveTargets;
		const done = await each(items, async (i) => {
			if (i.kind === 'file') return library.updateFile(i.file.id, { folderId: target });
			const f = await library.updateFolder(i.folder.id, { parentId: target });
			folderTree.upsert(f);
			return f;
		});
		if (searching) {
			// Results stay; only their location changed.
			searchTick++;
		} else if (target !== folderId) {
			removeLocal(done);
		}
		const where = folderTree.folders ? folderLabel(folderTree.folders, target) : 'the folder';
		const what = done.length === 1 ? `“${itemName(done[0])}”` : plural(done.length, 'item');
		toast.success(`Moved ${what} to ${where.split(' / ').pop()}`, {
			action: {
				label: 'Open',
				onClick: () => void goto(target ? `/library/${encodeURIComponent(target)}` : '/library')
			}
		});
	}

	async function remove() {
		const items = deleteTargets;
		const done = await each(items, (i) =>
			i.kind === 'file' ? library.deleteFile(i.file.id) : library.deleteFolder(i.folder.id)
		);
		removeLocal(done);
		usageChanged();
		toast.success(
			done.length === 1
				? `Deleted “${itemName(done[0])}”`
				: `Deleted ${plural(done.length, 'item')}`
		);
	}

	const deleteTitle = $derived(
		deleteTargets.length === 1
			? `Delete “${itemName(deleteTargets[0])}”?`
			: `Delete ${plural(deleteTargets.length, 'item')}?`
	);
	const deleteMessage = $derived.by(() => {
		const hasFolder = deleteTargets.some((i) => i.kind === 'folder');
		const names =
			deleteTargets.length > 1
				? deleteTargets
						.slice(0, 3)
						.map((i) => `“${itemName(i)}”`)
						.join(', ') + (deleteTargets.length > 3 ? ` and ${deleteTargets.length - 3} more` : '')
				: '';
		return [
			names && `${names}.`,
			hasFolder ? 'Folders are deleted with everything in them.' : '',
			'This can’t be undone.'
		]
			.filter(Boolean)
			.join(' ');
	});

	/* ------------------------------------------------------------ menus ------------ */

	function fileMenu(file: LibraryFile): MenuEntry[] {
		const isReady = file.status === 'ready';
		const manage = canManageFile(user, file);
		const notReady = file.status === 'processing' ? 'Processing' : 'Failed';
		// eslint-disable-next-line @typescript-eslint/no-redundant-type-constituents -- MenuEntry comes from a .svelte module
		const entries: (MenuEntry | false)[] = [
			{
				label: 'Watch in room…',
				icon: Tv,
				disabled: !isReady,
				hint: isReady ? undefined : notReady,
				onSelect: () => openWatch(file)
			},
			{ label: 'Preview', icon: Eye, onSelect: () => openPreview(file) },
			manage && {
				label: 'Rename',
				icon: Pencil,
				onSelect: () => {
					renameTarget = { kind: 'file', file };
					renameOpen = true;
				}
			},
			manage && {
				label: 'Move…',
				icon: FolderInput,
				onSelect: () => {
					moveTargets = [{ kind: 'file', file }];
					moveOpen = true;
				}
			},
			isReady && { label: 'Download', icon: Download, onSelect: () => downloadFile(file) },
			manage &&
				isReady &&
				file.compat === 'transcode' && {
					label: 'Convert',
					icon: Wand,
					onSelect: () => void convert(file)
				},
			manage && { separator: true },
			manage && {
				label: 'Delete',
				icon: Trash2,
				danger: true,
				onSelect: () => {
					deleteTargets = [{ kind: 'file', file }];
					deleteOpen = true;
				}
			}
		];
		return entries.filter((x): x is MenuEntry => !!x);
	}

	function folderMenu(folder: Folder): MenuEntry[] {
		if (!canManageFolder(user, folder)) return [];
		return [
			{
				label: 'Rename',
				icon: Pencil,
				onSelect: () => {
					renameTarget = { kind: 'folder', folder };
					renameOpen = true;
				}
			},
			{
				label: 'Move…',
				icon: FolderInput,
				onSelect: () => {
					moveTargets = [{ kind: 'folder', folder }];
					moveOpen = true;
				}
			},
			{ separator: true },
			{
				label: 'Delete',
				icon: Trash2,
				danger: true,
				onSelect: () => {
					deleteTargets = [{ kind: 'folder', folder }];
					deleteOpen = true;
				}
			}
		];
	}

	const moveTitle = $derived(
		moveTargets.length === 1
			? `Move “${itemName(moveTargets[0])}”`
			: `Move ${plural(moveTargets.length, 'item')}`
	);
	const moveCurrent = $derived.by(() => {
		const parents = new Set(
			moveTargets.map((i) => (i.kind === 'file' ? i.file.folderId : i.folder.parentId))
		);
		return parents.size === 1 ? [...parents][0] : undefined;
	});

	const viewOptions = [
		{ value: 'grid' as const, label: 'Grid view', icon: LayoutGrid, iconOnly: true },
		{ value: 'list' as const, label: 'List view', icon: List, iconOnly: true }
	];
</script>

<svelte:head>
	<title>{current ? site.title(current.name, 'Library') : site.title('Library')}</title>
</svelte:head>

<input
	bind:this={picker}
	type="file"
	multiple
	accept="video/*,audio/*,.mkv,.mka,.m4v,.mov,.avi,.wmv,.flv,.ts,.m2ts,.webm,.opus,.flac,.m4a"
	class="hidden"
	tabindex="-1"
	onchange={(e) => {
		startUpload(Array.from(e.currentTarget.files ?? []));
		e.currentTarget.value = '';
	}}
/>

<div class="flex flex-col gap-4">
	<!-- Row 1: where we are + create actions -->
	<div class="flex min-h-10 items-center gap-2">
		<h1 class="sr-only">{currentName}</h1>
		{#if listing || !folderId}
			<Breadcrumbs {crumbs} class="-ml-2 min-w-0 flex-1 text-lg" />
		{:else if loadError}
			<span class="flex-1"></span>
		{:else}
			<Skeleton class="h-6 w-48 flex-none" />
			<span class="flex-1"></span>
		{/if}
		<div class="flex shrink-0 items-center gap-2">
			{#if canDownload}
				<Button
					variant="ghost"
					icon={Link}
					class="max-lg:hidden"
					disabledReason={storage.reason}
					onclick={() => (addUrlOpen = true)}
				>
					Add from URL
				</Button>
				<Button
					variant="ghost"
					icon={Link}
					aria-label="Add from URL"
					tooltip="Add from URL"
					class="lg:hidden"
					disabledReason={storage.reason}
					onclick={() => (addUrlOpen = true)}
				/>
			{/if}
			<Button
				icon={FolderPlus}
				class="max-sm:hidden"
				disabledReason={noFolder}
				onclick={() => (newFolderOpen = true)}
			>
				New folder
			</Button>
			<Button
				icon={FolderPlus}
				aria-label="New folder"
				tooltip="New folder"
				class="sm:hidden"
				disabledReason={noFolder}
				onclick={() => (newFolderOpen = true)}
			/>
			<Button
				variant="primary"
				icon={Upload}
				disabledReason={noUpload}
				onclick={() => picker?.click()}
			>
				Upload
			</Button>
		</div>
	</div>

	<StorageHeader {storage} />

	<!-- Row 2: search / sort / view — or the bulk bar while items are selected -->
	<div
		class="sticky top-[calc(48px+env(safe-area-inset-top))] z-20 -mx-4 bg-bg/90 px-4 py-2 backdrop-blur-md md:top-[calc(56px+env(safe-area-inset-top))] md:-mx-6 md:px-6"
	>
		{#if selected.size}
			<div
				class="flex h-11 items-center gap-2 rounded-card border border-accent/40 bg-accent-soft pr-1.5 pl-3 sm:h-10"
				role="toolbar"
				aria-label="Selection"
			>
				<Checkbox checked aria-label="Clear selection" onCheckedChange={() => selected.clear()} />
				<span class="min-w-0 flex-1 truncate font-medium" aria-live="polite">
					{selected.size} selected
				</span>
				<Button
					size="sm"
					variant="ghost"
					icon={FolderInput}
					onclick={() => {
						moveTargets = selectedItems;
						moveOpen = true;
					}}
				>
					Move<span class="hidden sm:inline">…</span>
				</Button>
				<Button
					size="sm"
					variant="ghost"
					icon={Trash2}
					class="text-danger"
					onclick={() => {
						deleteTargets = selectedItems;
						deleteOpen = true;
					}}
				>
					Delete
				</Button>
				<Button
					size="sm"
					variant="ghost"
					icon={X}
					aria-label="Clear selection"
					tooltip="Clear selection"
					onclick={() => selected.clear()}
				/>
			</div>
		{:else}
			<div class="flex items-center gap-2">
				<search class="min-w-0 flex-1 sm:max-w-sm">
					<Input
						type="search"
						icon={Search}
						bind:value={query}
						placeholder="Search the library"
						aria-label="Search the library"
						autocomplete="off"
						spellcheck={false}
						onkeydown={(e) => e.key === 'Escape' && (query = '')}
					/>
				</search>
				<span class="hidden flex-1 sm:block"></span>
				{#if view === 'grid' || phone.current}
					<Menu label="Sort" items={sortItems}>
						{#snippet trigger(props: MenuTriggerProps)}
							<Button
								{...props}
								variant="ghost"
								icon={ArrowUpDown}
								aria-label="Sort"
								tooltip="Sort"
							/>
						{/snippet}
					</Menu>
				{/if}
				<Segmented label="View" value={view} options={viewOptions} onchange={setView} />
			</div>
		{/if}
	</div>

	{#if searching}
		<p class="-mt-2 text-sm text-muted" aria-live="polite">
			{#if results === null && !searchError}
				Searching…
			{:else if results}
				{plural(results.length, 'result')} for “{term}” in the whole library
				{#if results.length >= 100}<span class="text-faint"> · showing the first 100</span>{/if}
			{/if}
		</p>
	{:else if term.length === 1}
		<p class="-mt-2 text-sm text-faint">Type at least 2 characters to search.</p>
	{/if}

	<!-- Content -->
	{#if searching && searchError}
		<ErrorState title="Search failed" message={searchError} onRetry={() => searchTick++} />
	{:else if !searching && loadError?.notFound}
		<EmptyState icon={FolderOpen} title="This folder no longer exists.">
			<Button href="/library">Back to library</Button>
		</EmptyState>
	{:else if !searching && loadError}
		<ErrorState
			title="Couldn’t load the library"
			message={loadError.message}
			onRetry={() => load()}
		/>
	{:else if !ready}
		<div aria-busy="true" aria-label="Loading">
			{#if view === 'grid'}
				<div class="grid grid-cols-2 gap-3 sm:grid-cols-3 sm:gap-4 lg:grid-cols-4 xl:grid-cols-5">
					{#each [0, 1, 2, 3, 4, 5, 6, 7] as i (i)}
						<div class="overflow-hidden rounded-card border border-line bg-surface">
							<Skeleton class="aspect-video w-full" rounded="sm" />
							<div class="flex flex-col gap-2 p-3">
								<Skeleton class="h-4 w-4/5" />
								<Skeleton class="h-3 w-1/3" />
							</div>
						</div>
					{/each}
				</div>
			{:else}
				<div class="-mx-4 border-y border-line bg-surface sm:mx-0 sm:rounded-card sm:border">
					{#each [0, 1, 2, 3, 4, 5] as i (i)}
						<div class="flex items-center gap-3 border-b border-line px-4 py-3 last:border-0">
							<Skeleton class="h-8 w-12" rounded="control" />
							<Skeleton class="h-4 flex-1 sm:max-w-80" />
							<Skeleton class="hidden h-4 w-16 sm:block" />
							<Skeleton class="hidden h-4 w-20 md:block" />
						</div>
					{/each}
				</div>
			{/if}
		</div>
	{:else if !folders.length && !files.length}
		{#if searching}
			<EmptyState icon={SearchX} title="No files match “{term}”." compact>
				<Button size="sm" onclick={() => (query = '')}>Clear search</Button>
			</EmptyState>
		{:else if !noUpload}
			<EmptyState icon={FolderOpen} title="This folder is empty. Drop files here or use Upload.">
				<Button variant="primary" icon={Upload} onclick={() => picker?.click()}>Upload</Button>
			</EmptyState>
		{:else}
			<EmptyState icon={FolderOpen} title="This folder is empty." />
		{/if}
	{:else}
		{@const props = {
			folders,
			files,
			selected,
			selectable,
			ontoggle: toggle,
			folderMenu,
			fileMenu,
			onopen: openPreview,
			highlight,
			locate: searching ? locate : undefined,
			sort,
			onsort: sortBy
		}}
		{#if view === 'grid'}
			<GridView {...props} />
		{:else}
			<ListView {...props} />
		{/if}
	{/if}
</div>

<div aria-hidden="true" style:height="var(--upload-tray-space, 0px)"></div>

<DropOverlay
	visible={dragging}
	folderName={currentName}
	allowed={!noUpload}
	reason={storage.reason}
/>

<NameModal
	bind:open={newFolderOpen}
	title="New folder"
	confirmLabel="Create folder"
	placeholder="Movies"
	onsubmit={createFolder}
/>
<NameModal
	bind:open={renameOpen}
	title={renameTarget?.kind === 'folder' ? 'Rename folder' : 'Rename file'}
	initial={renameTarget ? itemName(renameTarget) : ''}
	selectBaseName={renameTarget?.kind === 'file'}
	confirmLabel="Rename"
	onsubmit={rename}
/>
<FolderPickerModal
	bind:open={moveOpen}
	title={moveTitle}
	confirmLabel="Move here"
	initial={folderId}
	current={moveCurrent}
	moving={moveTargets.flatMap((i) => (i.kind === 'folder' ? [i.folder.id] : []))}
	onconfirm={move}
/>
<ConfirmDialog
	bind:open={deleteOpen}
	title={deleteTitle}
	message={deleteMessage}
	onConfirm={remove}
/>
<PreviewModal
	bind:open={previewOpen}
	file={preview}
	folders={folderTree.folders}
	canConvert={!!preview && canManageFile(user, preview)}
	canEditSubtitles={!!preview && canManageFile(user, preview)}
	onwatch={openWatch}
	onconvert={(f) => void convert(f)}
/>
<WatchInRoomModal bind:open={watchOpen} file={watchTarget} />
{#if canDownload}
	<AddDownloadModal bind:open={addUrlOpen} {folderId} />
{/if}
