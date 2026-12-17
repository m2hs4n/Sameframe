<script lang="ts">
	import AudioLines from '@lucide/svelte/icons/audio-lines';
	import Download from '@lucide/svelte/icons/download';
	import Tv from '@lucide/svelte/icons/tv';
	import Wand from '@lucide/svelte/icons/wand-sparkles';
	import { library, type Folder, type LibraryFile } from '#lib/api';
	import { Avatar, Button, Modal, Time } from '#lib/ui';
	import { formatBytes, formatDuration } from '#lib/format.ts';
	import CcBadge from './CcBadge.svelte';
	import FileBadges from './FileBadges.svelte';
	import SubtitlesSection from './SubtitlesSection.svelte';
	import { codecLabel, folderLabel, resolutionLabel, siteOf, typeLabel } from './library';

	type Props = {
		open?: boolean;
		file: LibraryFile | null;
		folders?: Folder[] | null;
		canConvert?: boolean;
		/** May add, rename and delete subtitle tracks (owner, `canManageLibrary`, admin). */
		canEditSubtitles?: boolean;
		onwatch?: (file: LibraryFile) => void;
		onconvert?: (file: LibraryFile) => void;
	};
	let {
		open = $bindable(false),
		file,
		folders = null,
		canConvert = false,
		canEditSubtitles = false,
		onwatch,
		onconvert
	}: Props = $props();

	let mediaError = $state(false);
	$effect(() => {
		void file?.id;
		void file?.status;
		mediaError = false;
	});

	const ready = $derived(file?.status === 'ready');
	const src = $derived(file && ready ? library.fileStreamUrl(file.id) : null);

	const rows = $derived.by(() => {
		if (!file) return [];
		const r: { label: string; value: string }[] = [];
		r.push({
			label: 'Type',
			value: [file.kind === 'audio' ? 'Audio' : 'Video', typeLabel(file), file.mime]
				.filter(Boolean)
				.join(' · ')
		});
		if (file.kind === 'video')
			r.push({ label: 'Video codec', value: codecLabel(file.videoCodec) ?? '–' });
		r.push({ label: 'Audio codec', value: codecLabel(file.audioCodec) ?? '–' });
		const res = resolutionLabel(file);
		if (res) r.push({ label: 'Resolution', value: res });
		r.push({ label: 'Duration', value: formatDuration(file.duration) });
		r.push({ label: 'Size', value: formatBytes(file.size) });
		if (folders) r.push({ label: 'Folder', value: folderLabel(folders, file.folderId) });
		return r;
	});
</script>

<Modal bind:open title={file?.name ?? 'Preview'} size="lg" class="sm:w-[min(100%-32px,760px)]">
	{#if file}
		<div class="flex flex-col gap-5">
			<div class="-mx-5 overflow-hidden bg-player sm:mx-0 sm:rounded-card">
				{#if !ready}
					<div class="flex aspect-video flex-col items-center justify-center gap-3 p-6 text-center">
						<FileBadges {file} />
						<p class="max-w-sm text-base text-white/70">
							{file.status === 'processing'
								? 'This file is still being processed. It can be played once it’s ready.'
								: (file.error ?? 'This file couldn’t be processed.')}
						</p>
					</div>
				{:else if file.kind === 'audio'}
					<div class="flex flex-col items-center gap-4 p-6">
						<div
							class="flex aspect-square w-40 items-center justify-center overflow-hidden rounded-card bg-surface text-faint"
						>
							{#if file.thumbnail}
								<img src={file.thumbnail} alt="" class="size-full object-cover" />
							{:else}
								<AudioLines size={48} strokeWidth={1.25} aria-hidden="true" />
							{/if}
						</div>
						<audio
							{src}
							controls
							preload="metadata"
							class="w-full max-w-md"
							onerror={() => (mediaError = true)}
						></audio>
					</div>
				{:else}
					<!-- svelte-ignore a11y_media_has_caption -->
					<video
						{src}
						poster={file.thumbnail ?? undefined}
						controls
						playsinline
						preload="metadata"
						class="aspect-video max-h-[60dvh] w-full bg-player"
						onerror={() => (mediaError = true)}
					></video>
				{/if}
			</div>

			{#if mediaError || (ready && file.compat === 'transcode')}
				<div
					class="flex flex-col gap-3 rounded-card border border-warn/30 bg-warn/10 p-3 sm:flex-row sm:items-center"
					role={mediaError ? 'alert' : undefined}
				>
					<p class="flex-1 text-sm text-text">
						{mediaError
							? 'This media can’t be played in your browser.'
							: 'This file may not play in every browser.'}
						{#if file.compat === 'transcode'}
							Converting it to H.264/AAC makes it play everywhere.
						{/if}
						{#if file.error}
							<span class="mt-1 block text-warn">{file.error}</span>
						{/if}
					</p>
					{#if canConvert && file.compat === 'transcode' && onconvert}
						<Button size="sm" icon={Wand} onclick={() => onconvert(file)}>Convert</Button>
					{/if}
				</div>
			{/if}

			<div class="flex flex-wrap items-center gap-2">
				<FileBadges {file} />
				<CcBadge {file} />
			</div>

			<dl class="grid grid-cols-[auto_minmax(0,1fr)] gap-x-6 gap-y-2 text-base">
				{#each rows as r (r.label)}
					<dt class="text-muted">{r.label}</dt>
					<dd class="min-w-0 truncate tabular" title={r.value}>{r.value}</dd>
				{/each}
				<dt class="text-muted">Added</dt>
				<dd class="flex min-w-0 items-center gap-1.5">
					{#if file.owner}
						<Avatar name={file.owner.name} color={file.owner.avatarColor} size="xs" decorative />
						<span class="truncate">{file.owner.name}</span>
						<span class="text-faint">·</span>
					{/if}
					<Time ts={file.createdAt} class="shrink-0 text-muted" />
				</dd>
				<dt class="text-muted">Source</dt>
				<dd class="min-w-0">
					{#if file.source === 'download' && file.sourceUrl}
						<a
							href={file.sourceUrl}
							target="_blank"
							rel="noopener noreferrer"
							class="block truncate text-info hover:underline"
							title={file.sourceUrl}
						>
							{siteOf(file.sourceUrl)}
						</a>
					{:else}
						{file.source === 'download' ? 'Downloaded from a link' : 'Uploaded'}
					{/if}
				</dd>
			</dl>

			{#if file.kind === 'video' && file.status !== 'failed'}
				<SubtitlesSection {file} canEdit={canEditSubtitles} />
			{/if}
		</div>
	{/if}
	{#snippet footer()}
		{#if file && ready}
			<Button variant="ghost" icon={Download} href={library.fileDownloadUrl(file.id)} download="">
				Download
			</Button>
			{#if onwatch}
				<Button variant="primary" icon={Tv} onclick={() => onwatch(file)}>Watch in room…</Button>
			{/if}
		{:else}
			<Button onclick={() => (open = false)}>Close</Button>
		{/if}
	{/snippet}
</Modal>
