<script lang="ts">
	import { site } from '#lib/site.svelte.ts';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import CloudDownload from '@lucide/svelte/icons/cloud-download';
	import { downloads as api, errorMessage, events, type DownloadJob } from '#lib/api';
	import { Card, EmptyState, ErrorState, Skeleton } from '#lib/ui';
	import { session } from '#lib/session.svelte.ts';
	import { notifyError } from '#lib/plan-required.ts';
	import PageHeader from '#lib/components/PageHeader.svelte';
	import AddDownloadForm from '#lib/components/downloads/AddDownloadForm.svelte';
	import DownloadRow from '#lib/components/downloads/DownloadRow.svelte';
	import { sortJobs, upsertJob, type JobAction } from '#lib/components/downloads/downloads.ts';
	import { folderTree } from '#lib/components/library/folders.svelte.ts';
	import { folderLabel } from '#lib/components/library/library.ts';
	import WatchInRoomModal from '#lib/components/library/WatchInRoomModal.svelte';

	const initialUrl = page.url.searchParams.get('url') ?? '';

	let jobs = $state<DownloadJob[] | null>(null);
	let loadError = $state<string | null>(null);
	const busy = $state<Record<string, JobAction | null>>({});

	async function load() {
		try {
			jobs = sortJobs(await api.listDownloads());
			loadError = null;
		} catch (e) {
			if (!jobs) loadError = errorMessage(e);
		}
	}

	$effect(() => {
		void load();
		void folderTree.load();
		const offs = [
			events.on('download', (job) => {
				if (jobs) jobs = upsertJob(jobs, job);
			}),
			events.on('download.removed', ({ id }) => {
				if (jobs) jobs = jobs.filter((j) => j.id !== id);
			}),
			events.onOpen(({ reconnected }) => {
				if (reconnected) void load();
			})
		];
		return () => offs.forEach((off) => off());
	});

	const userId = $derived(session.user?.id);
	const folderText = (id: string | null) =>
		folderTree.folders ? folderLabel(folderTree.folders, id) : 'Library';

	let watchFile = $state<{ id: string; name: string } | null>(null);
	let watchOpen = $state(false);

	async function act(job: DownloadJob, action: JobAction) {
		if (action === 'open') {
			const base = job.folderId ? `/library/${encodeURIComponent(job.folderId)}` : '/library';
			return goto(job.fileId ? `${base}?file=${encodeURIComponent(job.fileId)}` : base);
		}
		if (action === 'watch') {
			if (!job.fileId) return;
			watchFile = { id: job.fileId, name: job.title ?? 'this video' };
			watchOpen = true;
			return;
		}
		busy[job.id] = action;
		try {
			if (action === 'remove') {
				await api.removeDownload(job.id);
				if (jobs) jobs = jobs.filter((j) => j.id !== job.id);
			} else {
				const fn =
					action === 'start'
						? api.startDownload
						: action === 'cancel'
							? api.cancelDownload
							: api.retryDownload;
				const next = await fn(job.id);
				if (jobs) jobs = upsertJob(jobs, next);
			}
		} catch (e) {
			notifyError(e);
		} finally {
			busy[job.id] = null;
		}
	}
</script>

<svelte:head><title>{site.title('Downloads')}</title></svelte:head>

<div class="flex flex-col gap-6">
	<PageHeader
		title="Downloads"
		description="Let the server fetch a video from a link and save it to the library."
	/>

	<Card>
		<h2 class="mb-4 text-md font-semibold">Add download</h2>
		<AddDownloadForm
			{initialUrl}
			autofocus={!initialUrl}
			oncreated={(job) => {
				if (jobs) jobs = upsertJob(jobs, job);
			}}
		/>
	</Card>

	<section aria-labelledby="jobs-title" class="flex flex-col gap-3">
		<h2 id="jobs-title" class="flex items-baseline gap-2 text-md font-semibold">
			Jobs
			{#if jobs?.length}<span class="text-sm font-normal text-faint tabular">
					{jobs.length}
				</span>{/if}
		</h2>
		{#if loadError}
			<ErrorState title="Couldn’t load downloads" message={loadError} onRetry={load} />
		{:else if !jobs}
			<ul
				class="divide-y divide-line rounded-card border border-line bg-surface"
				aria-busy="true"
				aria-label="Loading downloads"
			>
				{#each [0, 1, 2] as i (i)}
					<li class="flex gap-3 p-4">
						<Skeleton class="aspect-video w-24 shrink-0 sm:w-32" rounded="control" />
						<div class="flex flex-1 flex-col gap-2">
							<Skeleton class="h-4 w-2/3" />
							<Skeleton class="h-3 w-1/3" />
							<Skeleton class="mt-1 h-1 w-full" rounded="full" />
						</div>
					</li>
				{/each}
			</ul>
		{:else if jobs.length === 0}
			<EmptyState
				icon={CloudDownload}
				title="No downloads yet."
				description="Paste a link above. Downloads keep running on the server after you close this page."
			/>
		{:else}
			<ul class="divide-y divide-line rounded-card border border-line bg-surface">
				{#each jobs as job (job.id)}
					<DownloadRow
						{job}
						folder={folderText(job.folderId)}
						showOwner={!!job.createdBy && job.createdBy.id !== userId}
						busy={busy[job.id] ?? null}
						onaction={act}
					/>
				{/each}
			</ul>
		{/if}
	</section>
</div>

<div aria-hidden="true" style:height="var(--upload-tray-space, 0px)"></div>

<WatchInRoomModal bind:open={watchOpen} file={watchFile} />
