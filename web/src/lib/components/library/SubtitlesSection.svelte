<script lang="ts">
	/**
	 * The "Subtitles" section of a file's detail panel (DESIGN §9.2): the film's tracks, and for
	 * people who may edit the film (owner, `canManageLibrary`, admin) adding files (multi-select
	 * or drag-and-drop, uploaded one after another), a preview of what was read with an
	 * "Encoding" fix, rename and delete. Tracks are shared: everyone sees them in the room.
	 */
	import Captions from '@lucide/svelte/icons/captions';
	import CircleAlert from '@lucide/svelte/icons/circle-alert';
	import Pencil from '@lucide/svelte/icons/pencil';
	import Trash from '@lucide/svelte/icons/trash-2';
	import Upload from '@lucide/svelte/icons/upload';
	import X from '@lucide/svelte/icons/x';
	import { library, type LibraryFile, type Subtitle } from '#lib/api';
	import {
		Badge,
		Button,
		ConfirmDialog,
		Field,
		Input,
		Menu,
		Modal,
		Select,
		Spinner,
		toast
	} from '#lib/ui';
	import LanguagePicker from '#lib/subtitles/LanguagePicker.svelte';
	import { encodingOptions, encodingValue } from '#lib/subtitles/decode.ts';
	import { englishName, originLabel, trackTitles } from '#lib/subtitles/lang.ts';

	type Props = { file: LibraryFile; canEdit: boolean };
	let { file, canEdit }: Props = $props();

	const ACCEPT = '.srt,.vtt,.ass,.ssa';
	const OK_EXT = /\.(srt|vtt|ass|ssa)$/i;

	/** The list as last known: the file's own (SSE keeps it fresh) or our last answer. */
	let list = $state.raw<Subtitle[]>([]);
	$effect(() => {
		list = file.subtitles ?? [];
	});
	const titles = $derived(trackTitles(list));

	type Item = {
		key: number;
		name: string;
		state: 'waiting' | 'uploading' | 'done' | 'error';
		error?: string;
		subtitle?: Subtitle;
		preview?: string[];
		encoding?: string;
		recoding?: boolean;
	};
	let items = $state<Item[]>([]);
	let nextKey = 1;
	let running = false;
	let input = $state<HTMLInputElement | null>(null);
	let dragging = $state(0);

	// A different file: forget the previous file's upload results.
	let shownFor = '';
	$effect(() => {
		if (file.id !== shownFor) {
			shownFor = file.id;
			items = [];
		}
	});

	async function refresh() {
		try {
			list = await library.listSubtitles(file.id);
		} catch {
			/* the file event brings it */
		}
	}

	function enqueue(files: Iterable<File>) {
		const queued: { item: Item; file: File }[] = [];
		for (const f of files) {
			const item: Item = { key: nextKey++, name: f.name, state: 'waiting' };
			if (!OK_EXT.test(f.name)) {
				item.state = 'error';
				item.error = 'Only .srt, .vtt, .ass and .ssa files can be added.';
			}
			items.push(item);
			if (item.state === 'waiting') queued.push({ item: items[items.length - 1], file: f });
		}
		void run(queued);
	}

	let backlog: { item: Item; file: File }[] = [];
	async function run(more: { item: Item; file: File }[]) {
		backlog.push(...more);
		if (running) return;
		running = true;
		const fileId = file.id;
		try {
			while (backlog.length) {
				const { item, file: f } = backlog.shift()!;
				item.state = 'uploading';
				try {
					const res = await library.uploadSubtitle(fileId, f, { filename: f.name });
					item.state = 'done';
					item.subtitle = res.subtitle;
					item.preview = res.preview;
					item.encoding = res.detectedEncoding;
				} catch (e) {
					item.state = 'error';
					item.error = library.subtitleErrorMessage(e);
				}
			}
		} finally {
			running = false;
			backlog = [];
			if (fileId === file.id) await refresh();
		}
	}

	async function recode(item: Item, encoding: string) {
		if (!item.subtitle) return;
		item.recoding = true;
		try {
			const res = await library.setSubtitleEncoding(item.subtitle.id, encoding);
			item.preview = res.preview;
			item.encoding = encoding;
			item.subtitle = res.subtitle;
		} catch (e) {
			toast.error(library.subtitleErrorMessage(e));
		} finally {
			item.recoding = false;
		}
	}

	function onDrop(e: DragEvent) {
		e.preventDefault();
		dragging = 0;
		if (!canEdit || !e.dataTransfer?.files.length) return;
		enqueue(e.dataTransfer.files);
	}

	function hasFiles(e: DragEvent) {
		return !!e.dataTransfer?.types.includes('Files');
	}

	// ---- rename / delete ----
	let renaming = $state<Subtitle | null>(null);
	let renameOpen = $state(false);
	let label = $state('');
	let language = $state<string | null>(null);
	let renameBusy = $state(false);
	const labelError = $derived(
		!label.trim()
			? 'Enter a label.'
			: label.trim().length > 80
				? 'Use at most 80 characters.'
				: null
	);

	function startRename(t: Subtitle) {
		renaming = t;
		label = t.label;
		language = t.language;
		renameOpen = true;
	}

	async function saveRename(e: SubmitEvent) {
		e.preventDefault();
		const t = renaming;
		if (!t || labelError || renameBusy) return;
		renameBusy = true;
		try {
			const updated = await library.updateSubtitle(t.id, { label: label.trim(), language });
			list = list.map((x) => (x.id === updated.id ? updated : x));
			renameOpen = false;
		} catch (err) {
			toast.error(library.subtitleErrorMessage(err));
		} finally {
			renameBusy = false;
		}
	}

	let deleting = $state<Subtitle | null>(null);
	let deleteOpen = $state(false);

	async function remove() {
		const t = deleting;
		if (!t) return;
		try {
			await library.deleteSubtitle(t.id);
			list = list.filter((x) => x.id !== t.id);
			items = items.filter((i) => i.subtitle?.id !== t.id);
		} catch (err) {
			toast.error(library.subtitleErrorMessage(err));
		}
	}

	const trackById = (id: string) => list.find((t) => t.id === id)!;
</script>

<section
	class={[
		'relative flex flex-col gap-3 rounded-card border p-3 transition-colors duration-150',
		dragging ? 'border-accent bg-accent-soft' : 'border-line'
	]}
	aria-labelledby="subs-heading"
	data-testid="subtitles-section"
	ondragenter={(e) => {
		if (canEdit && hasFiles(e)) {
			e.preventDefault();
			dragging++;
		}
	}}
	ondragover={(e) => {
		if (canEdit && hasFiles(e)) e.preventDefault();
	}}
	ondragleave={() => (dragging = Math.max(0, dragging - 1))}
	ondrop={onDrop}
>
	<div class="flex items-center gap-2">
		<Captions size={18} strokeWidth={1.75} class="text-muted" aria-hidden="true" />
		<h3 id="subs-heading" class="flex-1 text-md font-semibold">Subtitles</h3>
		{#if canEdit}
			<Button size="sm" icon={Upload} onclick={() => input?.click()} data-testid="subs-add">
				Add subtitle file
			</Button>
			<input
				bind:this={input}
				type="file"
				accept={ACCEPT}
				multiple
				class="hidden"
				data-testid="subs-input"
				onchange={(e) => {
					const el = e.currentTarget;
					if (el.files?.length) enqueue(Array.from(el.files));
					el.value = '';
				}}
			/>
		{/if}
	</div>

	{#if list.length}
		<ul class="flex flex-col divide-y divide-line" data-testid="subs-list">
			{#each titles as t (t.id)}
				{@const track = trackById(t.id)}
				<li class="flex min-h-11 items-center gap-3 py-1.5" data-testid="subs-track">
					<div class="flex min-w-0 flex-1 flex-col">
						<span class="truncate text-base" dir="auto" lang={t.lang ?? undefined}>{t.title}</span>
						<span class="truncate text-sm text-muted" dir="auto">
							{[
								t.detail,
								track.language
									? `${englishName(track.language) ?? track.language} (${track.language})`
									: 'Language unknown'
							]
								.filter(Boolean)
								.join(' · ')}
						</span>
					</div>
					<Badge>{originLabel(track.origin)}</Badge>
					{#if canEdit}
						<Menu
							label="Subtitle actions for {track.label}"
							items={[
								{ label: 'Rename…', icon: Pencil, onSelect: () => startRename(track) },
								{
									label: 'Delete…',
									icon: Trash,
									danger: true,
									onSelect: () => {
										deleting = track;
										deleteOpen = true;
									}
								}
							]}
						/>
					{/if}
				</li>
			{/each}
		</ul>
	{:else}
		<p class="text-sm text-muted">
			{canEdit
				? 'No subtitles yet. Add .srt, .vtt, .ass or .ssa files, or drop them here. The language is read from the name, e.g. Film.fa.srt.'
				: 'No subtitles for this film.'}
		</p>
	{/if}

	{#if items.length}
		<ul class="flex flex-col gap-2" aria-live="polite" data-testid="subs-uploads">
			{#each items as item (item.key)}
				<li
					class="flex flex-col gap-2 rounded-control bg-surface-2 p-2.5"
					data-testid="subs-upload"
					data-state={item.state}
				>
					<div class="flex items-center gap-2 text-sm">
						{#if item.state === 'uploading' || item.state === 'waiting'}
							<Spinner size={14} label={item.state === 'waiting' ? 'Waiting' : 'Uploading'} />
						{:else if item.state === 'error'}
							<CircleAlert
								size={14}
								strokeWidth={2}
								class="shrink-0 text-danger"
								aria-hidden="true"
							/>
						{/if}
						<span class="min-w-0 flex-1 truncate font-medium" dir="auto">{item.name}</span>
						<span class="shrink-0 text-muted">
							{item.state === 'waiting'
								? 'Waiting…'
								: item.state === 'uploading'
									? 'Adding…'
									: item.state === 'done'
										? `Added as ${item.subtitle?.label ?? ''}`
										: ''}
						</span>
						{#if item.state === 'done' || item.state === 'error'}
							<button
								type="button"
								class="rounded-[6px] p-1 text-muted hover:bg-surface-3 hover:text-text"
								aria-label="Dismiss"
								onclick={() => (items = items.filter((i) => i.key !== item.key))}
							>
								<X size={14} strokeWidth={2} aria-hidden="true" />
							</button>
						{/if}
					</div>
					{#if item.state === 'error'}
						<p class="text-sm text-danger" role="alert">{item.error}</p>
					{:else if item.state === 'done'}
						<div
							class="flex flex-col gap-0.5 rounded-[6px] bg-player px-3 py-2 text-base text-white"
							data-testid="subs-preview"
						>
							{#each item.preview ?? [] as line, i (i)}
								<p class="line-clamp-2 text-center whitespace-pre-line" dir="auto">{line}</p>
							{:else}
								<p class="text-white/60">No preview.</p>
							{/each}
						</div>
						{#if item.subtitle?.origin === 'upload' && item.encoding}
							<label class="flex flex-wrap items-center gap-2 text-sm text-muted">
								<span>Text looks wrong? Encoding</span>
								<Select
									size="sm"
									class="w-auto min-w-56 flex-1 sm:flex-none"
									value={encodingValue(item.encoding)}
									options={encodingOptions(item.encoding)}
									disabled={item.recoding}
									aria-label="Encoding"
									data-testid="subs-encoding"
									onchange={(e) => void recode(item, (e.currentTarget as HTMLSelectElement).value)}
								/>
								{#if item.recoding}<Spinner size={14} label="Reading again" />{/if}
							</label>
						{/if}
					{/if}
				</li>
			{/each}
		</ul>
	{/if}

	{#if dragging}
		<div
			class="pointer-events-none absolute inset-0 flex items-center justify-center rounded-card text-base font-medium text-accent"
		>
			Drop subtitle files to add them
		</div>
	{/if}
</section>

<Modal bind:open={renameOpen} title="Edit subtitle track" size="sm">
	<form id="subs-rename" class="flex flex-col gap-4" onsubmit={saveRename} novalidate>
		<Field label="Label" error={labelError}>
			{#snippet children(a)}
				<Input {...a} bind:value={label} maxlength={80} dir="auto" />
			{/snippet}
		</Field>
		<Field label="Language" hint="Viewers who prefer this language get this track automatically.">
			{#snippet children(a)}
				<LanguagePicker id={a.id} bind:value={language} />
			{/snippet}
		</Field>
	</form>
	{#snippet footer()}
		<Button onclick={() => (renameOpen = false)}>Cancel</Button>
		<Button type="submit" form="subs-rename" variant="primary" loading={renameBusy}>Save</Button>
	{/snippet}
</Modal>

<ConfirmDialog
	bind:open={deleteOpen}
	title="Delete “{deleting?.label ?? ''}”?"
	message="The track is removed for everyone. Anyone watching with it switches to no subtitles."
	confirmLabel="Delete"
	onConfirm={remove}
/>
