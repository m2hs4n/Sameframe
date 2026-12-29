<script lang="ts">
	import CircleAlert from '@lucide/svelte/icons/circle-alert';
	import Clapperboard from '@lucide/svelte/icons/clapperboard';
	import CloudDownload from '@lucide/svelte/icons/cloud-download';
	import FolderIcon from '@lucide/svelte/icons/folder';
	import Link from '@lucide/svelte/icons/link';
	import X from '@lucide/svelte/icons/x';
	import {
		downloads,
		errorMessage,
		isApiError,
		type DownloadJob,
		type DownloadProbe,
		type DownloadQuality
	} from '#lib/api';
	import {
		Button,
		Checkbox,
		Field,
		Input,
		Segmented,
		Select,
		Skeleton,
		Spinner,
		toast
	} from '#lib/ui';
	import { formatDayTime, formatDuration } from '#lib/format.ts';
	import { isPlanLimit } from '#lib/billing/storage.ts';
	import PlanNotice from '#lib/components/billing/PlanNotice.svelte';
	import FolderPickerModal from '#lib/components/library/FolderPickerModal.svelte';
	import { folderTree } from '#lib/components/library/folders.svelte.ts';
	import { folderLabel, siteOf } from '#lib/components/library/library.ts';
	import { QUALITIES, checkUrl, defaultLater, fromLocalInput, toLocalInput } from './downloads';

	type Props = {
		/** Prefill (e.g. `?url=` from the room page). Probed right away. */
		initialUrl?: string;
		/** Preselected target folder. */
		folderId?: string | null;
		autofocus?: boolean;
		oncreated?: (job: DownloadJob) => void;
		/** Shown next to the submit button (e.g. "Cancel" in the modal). */
		secondary?: import('svelte').Snippet;
	};
	let {
		initialUrl = '',
		folderId: initialFolder = null,
		autofocus = false,
		oncreated,
		secondary
	}: Props = $props();

	// svelte-ignore state_referenced_locally
	let url = $state(initialUrl);
	// svelte-ignore state_referenced_locally
	let folderId = $state<string | null>(initialFolder);
	let quality = $state<DownloadQuality>('1080');
	/** Also fetch the subtitles the site offers (DESIGN §9.2). */
	let withSubtitles = $state(true);
	let when = $state<'now' | 'later' | 'hold'>('now');
	let laterValue = $state(toLocalInput(defaultLater()));
	let submitted = $state(false);
	let busy = $state(false);
	let submitError = $state<string | null>(null);
	/** The error is a plan limit (PRODUCTION §5): explained calmly, with the way to the plans. */
	let planLimit = $state(false);
	let pickerOpen = $state(false);
	let urlEl = $state<HTMLInputElement | null>(null);

	$effect(() => {
		void folderTree.load();
	});
	const folderText = $derived(
		folderTree.folders ? folderLabel(folderTree.folders, folderId) : folderId ? '…' : 'Library'
	);

	/* ----------------------------------------------------------- probe ------------- */

	type ProbeState =
		| { s: 'idle' }
		| { s: 'loading'; slow: boolean }
		| { s: 'ok'; info: DownloadProbe }
		| { s: 'not-video'; info: DownloadProbe }
		| { s: 'error'; message: string };

	let probe = $state<ProbeState>({ s: 'idle' });
	let probedUrl = '';
	let probeCtl: AbortController | null = null;
	let debounce: ReturnType<typeof setTimeout> | null = null;

	const urlProblem = $derived(checkUrl(url));

	async function runProbe(target: string) {
		if (debounce) clearTimeout(debounce);
		if (target === probedUrl && probe.s !== 'error') return;
		probeCtl?.abort();
		const ctl = new AbortController();
		probeCtl = ctl;
		probedUrl = target;
		probe = { s: 'loading', slow: false };
		const slowTimer = setTimeout(() => {
			if (probe.s === 'loading' && probeCtl === ctl) probe = { s: 'loading', slow: true };
		}, 4000);
		try {
			const info = await downloads.probeDownload(target, ctl.signal);
			if (probeCtl !== ctl) return;
			probe = info.isVideo ? { s: 'ok', info } : { s: 'not-video', info };
		} catch (e) {
			if (probeCtl !== ctl || (isApiError(e) && e.code === 'aborted')) return;
			probe = { s: 'error', message: errorMessage(e) };
		} finally {
			clearTimeout(slowTimer);
		}
	}

	function schedule(delay: number) {
		if (debounce) clearTimeout(debounce);
		submitError = null;
		const target = url.trim();
		if (checkUrl(target)) {
			probeCtl?.abort();
			probeCtl = null;
			probedUrl = '';
			probe = { s: 'idle' };
			return;
		}
		debounce = setTimeout(() => void runProbe(target), delay);
	}

	$effect(() => {
		if (autofocus && urlEl) urlEl.focus();
	});

	// Prefilled link: check it straight away.
	$effect(() => {
		if (initialUrl && !checkUrl(initialUrl)) void runProbe(initialUrl.trim());
		return () => {
			probeCtl?.abort();
			if (debounce) clearTimeout(debounce);
		};
	});

	function clearUrl() {
		url = '';
		schedule(0);
		urlEl?.focus();
	}

	/* ----------------------------------------------------------- submit ------------ */

	const laterTs = $derived(fromLocalInput(laterValue));
	const laterError = $derived(
		when !== 'later'
			? null
			: laterTs === null
				? 'Pick a date and time.'
				: laterTs <= Date.now()
					? 'Pick a time in the future.'
					: null
	);
	let urlTouched = $state(false);
	const urlError = $derived(
		probe.s === 'not-video'
			? 'This link doesn’t contain a video.'
			: probe.s === 'error'
				? probe.message
				: submitted || (urlTouched && url.trim())
					? urlProblem
					: null
	);

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		submitted = true;
		submitError = null;
		if (urlProblem || laterError || probe.s === 'not-video' || busy) return;
		busy = true;
		try {
			const job = await downloads.createDownload({
				url: url.trim(),
				folderId,
				quality,
				startAt: when === 'later' ? laterTs : null,
				hold: when === 'hold',
				subtitles: withSubtitles
			});
			toast.success(
				job.status === 'scheduled' && job.startAt
					? `Download scheduled for ${formatDayTime(job.startAt)}`
					: job.status === 'held'
						? 'Download added on hold'
						: 'Download started'
			);
			url = '';
			probe = { s: 'idle' };
			probedUrl = '';
			submitted = false;
			urlTouched = false;
			when = 'now';
			oncreated?.(job);
		} catch (err) {
			submitError = errorMessage(err);
			planLimit = isPlanLimit(err);
		} finally {
			busy = false;
		}
	}

	const WHEN = [
		{ value: 'now' as const, label: 'Now' },
		{ value: 'later' as const, label: 'Later…' },
		{ value: 'hold' as const, label: 'Hold' }
	];
	const whenHint = $derived(
		when === 'hold'
			? 'Added on hold. Start it from the list when you’re ready.'
			: when === 'later' && laterTs && !laterError
				? `Starts ${formatDayTime(laterTs)}.`
				: null
	);
</script>

<form class="flex flex-col gap-4" onsubmit={submit} novalidate>
	<Field label="Video link" error={urlError} hideLabel>
		{#snippet children(a)}
			<Input
				{...a}
				bind:ref={urlEl}
				bind:value={url}
				type="url"
				inputmode="url"
				icon={Link}
				placeholder="Paste a link to a video page or file"
				autocomplete="off"
				spellcheck={false}
				oninput={() => schedule(600)}
				onpaste={() => setTimeout(() => schedule(0), 0)}
				onblur={() => {
					urlTouched = true;
					schedule(0);
				}}
			>
				{#snippet trailing()}
					{#if probe.s === 'loading'}
						<span class="flex size-9 items-center justify-center text-muted">
							<Spinner size={16} label="Checking link" />
						</span>
					{:else if url}
						<Button variant="ghost" size="sm" icon={X} aria-label="Clear link" onclick={clearUrl} />
					{/if}
				{/snippet}
			</Input>
		{/snippet}
	</Field>

	{#if probe.s === 'loading'}
		<div class="flex items-center gap-3" aria-busy="true" aria-label="Checking link">
			<Skeleton class="aspect-video w-24 shrink-0" rounded="control" />
			<div class="flex flex-1 flex-col gap-2">
				<Skeleton class="h-4 w-3/4" />
				<p class="text-sm text-muted">
					{probe.slow ? 'Still checking… some sites take up to 30 seconds.' : 'Checking the link…'}
				</p>
			</div>
		</div>
	{:else if probe.s === 'ok' || probe.s === 'not-video'}
		{@const info = probe.info}
		<div
			class={[
				'flex items-center gap-3 rounded-card border p-2',
				probe.s === 'ok' ? 'border-line bg-surface-2/50' : 'border-danger/30 bg-danger/5'
			]}
		>
			<div
				class="relative flex aspect-video w-24 shrink-0 items-center justify-center overflow-hidden rounded-[6px] bg-surface-3 text-faint sm:w-28"
			>
				{#if info.thumbnail}
					<img
						src={info.thumbnail}
						alt=""
						referrerpolicy="no-referrer"
						class="absolute inset-0 size-full object-cover"
					/>
				{:else}
					<Clapperboard size={20} strokeWidth={1.5} aria-hidden="true" />
				{/if}
				{#if info.duration}
					<span
						class="absolute right-1 bottom-1 rounded-[4px] bg-black/75 px-1 text-xs text-white tabular"
					>
						{formatDuration(info.duration)}
					</span>
				{/if}
			</div>
			<div class="flex min-w-0 flex-1 flex-col gap-0.5">
				<p class="line-clamp-2 font-medium break-words">{info.title ?? siteOf(url)}</p>
				<p class="truncate text-sm text-muted">
					{info.extractor ?? siteOf(url)}
					{#if probe.s === 'not-video'}
						· <span class="text-danger">no video</span>
					{/if}
				</p>
			</div>
			{#if probe.s === 'not-video'}
				<CircleAlert size={18} class="mr-1 shrink-0 text-danger" aria-hidden="true" />
			{/if}
		</div>
	{/if}

	<div
		class="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-[minmax(0,1.4fr)_minmax(0,0.8fr)_auto]"
	>
		<div class="flex min-w-0 flex-col gap-1.5">
			<span class="text-sm font-medium" id="dl-folder-label">Save to</span>
			<button
				type="button"
				aria-labelledby="dl-folder-label dl-folder-value"
				class="flex h-11 w-full min-w-0 items-center gap-2 rounded-control border border-line bg-surface-2 px-3 text-left text-md transition-colors duration-150 hover:border-faint/60 sm:h-10 sm:text-base"
				onclick={() => (pickerOpen = true)}
			>
				<FolderIcon size={16} strokeWidth={1.75} class="shrink-0 text-muted" aria-hidden="true" />
				<span id="dl-folder-value" class="min-w-0 flex-1 truncate" title={folderText}>
					{folderText}
				</span>
				<span class="shrink-0 text-sm text-muted">Change</span>
			</button>
		</div>
		<Field label="Quality">
			{#snippet children(a)}
				<Select {...a} bind:value={quality} options={QUALITIES} />
			{/snippet}
		</Field>
		<div class="flex flex-col gap-1.5 sm:col-span-2 lg:col-span-1">
			<span class="text-sm font-medium" id="dl-when-label">When</span>
			<Segmented label="When" bind:value={when} options={WHEN} block class="lg:w-auto" />
		</div>
	</div>

	<Checkbox bind:checked={withSubtitles} label="Also fetch subtitles" class="self-start" />

	{#if when === 'later'}
		<Field label="Start at" error={laterError} class="sm:max-w-xs">
			{#snippet children(a)}
				<Input
					{...a}
					type="datetime-local"
					bind:value={laterValue}
					min={toLocalInput(Date.now())}
				/>
			{/snippet}
		</Field>
	{/if}

	<div class="flex flex-col-reverse gap-3 sm:flex-row sm:items-center">
		<p class="min-w-0 flex-1 text-sm text-muted">
			{#if submitError && submitError !== urlError}
				{#if planLimit}
					<PlanNotice message={submitError} />
				{:else}
					<span class="text-danger" role="alert">{submitError}</span>
				{/if}
			{:else if whenHint}
				{whenHint}
			{:else}
				Only video is accepted. The server downloads it, so you can close this page.
			{/if}
		</p>
		<div class="flex flex-col-reverse gap-2 sm:flex-row [&>*]:w-full sm:[&>*]:w-auto">
			{@render secondary?.()}
			<Button
				type="submit"
				variant="primary"
				icon={CloudDownload}
				loading={busy}
				disabled={probe.s === 'not-video'}
			>
				Download
			</Button>
		</div>
	</div>
</form>

<FolderPickerModal
	bind:open={pickerOpen}
	title="Save downloads to"
	confirmLabel="Choose folder"
	initial={folderId}
	onconfirm={(id) => (folderId = id)}
/>
