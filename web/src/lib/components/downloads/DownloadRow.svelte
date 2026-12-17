<script lang="ts">
	import CalendarClock from '@lucide/svelte/icons/calendar-clock';
	import Clapperboard from '@lucide/svelte/icons/clapperboard';
	import FolderOpen from '@lucide/svelte/icons/folder-open';
	import Play from '@lucide/svelte/icons/play';
	import RotateCw from '@lucide/svelte/icons/rotate-cw';
	import Square from '@lucide/svelte/icons/square';
	import Trash2 from '@lucide/svelte/icons/trash-2';
	import Tv from '@lucide/svelte/icons/tv';
	import type { DownloadJob } from '#lib/api';
	import { Avatar, Badge, Button, Progress, Time, clock } from '#lib/ui';
	import { formatDayTime } from '#lib/format.ts';
	import { siteOf } from '#lib/components/library/library.ts';
	import {
		ACTIVE,
		STATUS,
		jobActions,
		progressLine,
		qualityLabel,
		type JobAction
	} from './downloads';

	type Props = {
		job: DownloadJob;
		/** `Library / Movies` */
		folder: string;
		/** Show who started it (admins see everyone's jobs). */
		showOwner?: boolean;
		/** Action in flight for this job. */
		busy?: JobAction | null;
		onaction: (job: DownloadJob, action: JobAction) => void;
	};
	let { job, folder, showOwner = false, busy = null, onaction }: Props = $props();

	const st = $derived(STATUS[job.status]);
	const actions = $derived(jobActions(job));
	const active = $derived(ACTIVE.includes(job.status));
	let broken = $state(false);

	const LABELS: Record<JobAction, { label: string; icon: typeof Play }> = {
		start: { label: 'Start now', icon: Play },
		cancel: { label: 'Cancel', icon: Square },
		retry: { label: 'Retry', icon: RotateCw },
		open: { label: 'Open in library', icon: FolderOpen },
		watch: { label: 'Watch in room', icon: Tv },
		remove: { label: 'Remove', icon: Trash2 }
	};
</script>

<li class="flex flex-col gap-3 p-3 sm:flex-row sm:p-4" aria-label={job.title ?? job.url}>
	<div class="flex min-w-0 flex-1 gap-3">
		<div
			class="relative flex aspect-video w-24 shrink-0 items-center justify-center self-start overflow-hidden rounded-control bg-surface-2 text-faint sm:w-32"
		>
			{#if job.thumbnail && !broken}
				<img
					src={job.thumbnail}
					alt=""
					loading="lazy"
					referrerpolicy="no-referrer"
					class="absolute inset-0 size-full object-cover"
					onerror={() => (broken = true)}
				/>
			{:else}
				<Clapperboard size={22} strokeWidth={1.5} aria-hidden="true" />
			{/if}
		</div>

		<div class="flex min-w-0 flex-1 flex-col gap-1.5">
			<div class="flex min-w-0 items-start gap-2">
				<p
					class={[
						'min-w-0 flex-1 font-medium break-words',
						job.title ? 'line-clamp-2' : 'line-clamp-2 font-mono text-sm break-all'
					]}
					title={job.title ?? job.url}
				>
					{job.title ?? job.url}
				</p>
				<Badge tone={st.tone} dot={!!st.pulse} pulse={st.pulse} shimmer={st.shimmer} class="mt-px">
					{st.label}
				</Badge>
			</div>

			<p class="flex min-w-0 flex-wrap items-center gap-x-1.5 text-sm text-muted">
				<a
					href={job.url}
					target="_blank"
					rel="noopener noreferrer"
					class="max-w-48 truncate hover:text-text hover:underline"
				>
					{siteOf(job.url)}
				</a>
				<span aria-hidden="true" class="text-faint">·</span>
				<span class="max-w-64 truncate" title={folder}>{folder}</span>
				<span aria-hidden="true" class="text-faint">·</span>
				<span>{qualityLabel(job.quality)}</span>
				{#if job.subtitles}
					<span aria-hidden="true" class="text-faint">·</span>
					<span title="Subtitles the site offers are fetched too">With subtitles</span>
				{/if}
				{#if showOwner && job.createdBy}
					<span aria-hidden="true" class="text-faint">·</span>
					<span class="inline-flex min-w-0 items-center gap-1">
						<Avatar
							name={job.createdBy.name}
							color={job.createdBy.avatarColor}
							size="xs"
							decorative
						/>
						<span class="truncate">{job.createdBy.name}</span>
					</span>
				{/if}
			</p>

			{#if active}
				<div class="mt-1 flex flex-col gap-1.5">
					<Progress
						value={job.status === 'downloading' ? job.progress : null}
						size="sm"
						label="Download progress"
					/>
					<p class="text-sm text-muted tabular">{progressLine(job)}</p>
				</div>
			{:else if job.status === 'scheduled' && job.startAt}
				<p class="inline-flex items-center gap-1.5 text-sm text-info">
					<CalendarClock size={14} strokeWidth={1.75} aria-hidden="true" />
					<span>Starts {formatDayTime(job.startAt, clock.now)}</span>
				</p>
			{:else if job.status === 'held'}
				<p class="text-sm text-muted">Waiting for you to start it.</p>
			{:else if job.status === 'failed'}
				<p
					class="rounded-control border border-danger/25 bg-danger/8 px-2.5 py-1.5 font-mono text-sm break-words whitespace-pre-wrap text-danger select-text"
				>
					{job.error ?? 'The download failed.'}
				</p>
			{:else if job.status === 'completed'}
				<p class="text-sm text-muted">
					Finished <Time ts={job.finishedAt ?? job.createdAt} />
				</p>
			{:else if job.status === 'cancelled'}
				<p class="text-sm text-muted">
					Cancelled <Time ts={job.finishedAt ?? job.createdAt} />
				</p>
			{/if}
		</div>
	</div>

	{#if actions.length}
		<div
			class="flex flex-wrap items-center justify-end gap-1 sm:w-auto sm:max-w-52 sm:flex-col sm:items-stretch sm:justify-start"
		>
			{#each actions as a (a)}
				{@const meta = LABELS[a]}
				<Button
					size="sm"
					variant={a === 'start' || a === 'retry' || a === 'watch' ? 'secondary' : 'ghost'}
					icon={meta.icon}
					loading={busy === a}
					disabled={!!busy && busy !== a}
					class={[a === 'remove' && 'text-muted', 'sm:justify-start']}
					onclick={() => onaction(job, a)}
				>
					{meta.label}
				</Button>
			{/each}
		</div>
	{/if}
</li>
