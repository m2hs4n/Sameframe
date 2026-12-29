<script lang="ts">
	import AudioLines from '@lucide/svelte/icons/audio-lines';
	import CircleAlert from '@lucide/svelte/icons/circle-alert';
	import CircleCheck from '@lucide/svelte/icons/circle-check';
	import Film from '@lucide/svelte/icons/film';
	import FolderOpen from '@lucide/svelte/icons/folder-open';
	import Pause from '@lucide/svelte/icons/pause';
	import Play from '@lucide/svelte/icons/play';
	import RotateCw from '@lucide/svelte/icons/rotate-cw';
	import X from '@lucide/svelte/icons/x';
	import { Button, Progress } from '#lib/ui';
	import { formatBytes, formatSpeed } from '#lib/format.ts';
	import { shortEta } from '#lib/upload/plan.ts';
	import { uploads, type UploadTask } from '#lib/upload/uploads.svelte.ts';
	import PlanNotice from '#lib/components/billing/PlanNotice.svelte';
	import { extension } from './library';

	type Props = {
		task: UploadTask;
		/** Epoch ms, ticking while something waits to retry. */
		now: number;
		/** Ask the tray to open a file picker to resume an interrupted upload. */
		onpick: (task: UploadTask) => void;
	};
	let { task, now, onpick }: Props = $props();

	const AUDIO = new Set(['mp3', 'm4a', 'aac', 'ogg', 'oga', 'opus', 'flac', 'wav', 'weba', 'mka']);
	const isAudio = $derived(task.file?.type.startsWith('audio/') || AUDIO.has(extension(task.name)));

	const tone = $derived(
		task.status === 'failed'
			? 'danger'
			: task.status === 'done'
				? 'ok'
				: task.status === 'paused' || task.status === 'interrupted' || task.status === 'queued'
					? 'muted'
					: 'accent'
	);

	const sizes = $derived(`${formatBytes(task.sent)} / ${formatBytes(task.size)}`);
	const pct = $derived(`${Math.floor(task.progress * 100)}%`);

	const line = $derived.by(() => {
		switch (task.status) {
			case 'queued':
				return 'Waiting…';
			case 'uploading': {
				const parts = [sizes];
				if (task.speed !== null) parts.push(formatSpeed(task.speed));
				const eta = shortEta(task.eta);
				if (eta) parts.push(eta);
				return parts.join(' · ');
			}
			case 'retrying': {
				const secs = task.retryAt ? Math.max(0, Math.ceil((task.retryAt - now) / 1000)) : 0;
				return `${task.notice ?? 'Connection lost.'} Retrying${secs ? ` in ${secs} s` : ''}…`;
			}
			case 'finishing':
				return 'Finishing…';
			case 'paused':
				return `Paused · ${pct} · ${sizes}`;
			case 'interrupted':
				return `Interrupted at ${pct}. Pick the file again to resume.`;
			case 'done':
				return `Uploaded to ${task.folderName}`;
			case 'failed':
				return task.error ?? 'Upload failed.';
		}
	});

	const folderHref = $derived(
		task.folderId ? `/library/${encodeURIComponent(task.folderId)}` : '/library'
	);
</script>

<li class="flex gap-3 px-4 py-3" aria-label={task.name}>
	<div
		class={[
			'mt-0.5 flex size-8 shrink-0 items-center justify-center rounded-control',
			task.status === 'done'
				? 'bg-ok/14 text-ok'
				: task.status === 'failed'
					? 'bg-danger/14 text-danger'
					: 'bg-surface-2 text-muted'
		]}
	>
		{#if task.status === 'done'}
			<CircleCheck size={16} strokeWidth={1.75} aria-hidden="true" />
		{:else if task.status === 'failed'}
			<CircleAlert size={16} strokeWidth={1.75} aria-hidden="true" />
		{:else if isAudio}
			<AudioLines size={16} strokeWidth={1.75} aria-hidden="true" />
		{:else}
			<Film size={16} strokeWidth={1.75} aria-hidden="true" />
		{/if}
	</div>

	<div class="flex min-w-0 flex-1 flex-col gap-1.5">
		<div class="flex min-w-0 items-center gap-2">
			<p class="min-w-0 flex-1 truncate text-base font-medium" title={task.name}>{task.name}</p>
			{#if task.status === 'uploading' || task.status === 'retrying' || task.status === 'finishing'}
				<span class="shrink-0 text-sm text-muted tabular">{pct}</span>
			{/if}
		</div>
		{#if task.status !== 'done'}
			<Progress
				value={task.status === 'finishing' ? null : task.progress}
				{tone}
				size="xs"
				label="Upload progress of {task.name}"
			/>
		{/if}
		<p
			class={[
				'text-sm break-words tabular',
				task.status === 'failed'
					? 'text-danger'
					: task.status === 'retrying'
						? 'text-warn'
						: 'text-muted'
			]}
			aria-live={task.status === 'failed' || task.status === 'retrying' ? 'polite' : undefined}
		>
			{#if task.status === 'done'}
				Uploaded to <a
					href={folderHref}
					class="text-text underline decoration-faint underline-offset-2 hover:decoration-text"
				>
					{task.folderName}
				</a><span class="text-faint">&nbsp;· processing on the server</span>
			{:else if task.status === 'failed' && task.planLimit}
				<PlanNotice message={line} />
			{:else}
				{line}
			{/if}
		</p>
	</div>

	<div class="-mr-2 flex shrink-0 items-start gap-0.5">
		{#if task.status === 'interrupted'}
			<Button size="sm" variant="ghost" icon={FolderOpen} onclick={() => onpick(task)}>
				Resume…
			</Button>
		{:else if task.canPause}
			<Button
				size="sm"
				variant="ghost"
				icon={Pause}
				aria-label="Pause {task.name}"
				tooltip="Pause"
				onclick={() => uploads.pause(task)}
			/>
		{:else if task.status === 'paused'}
			<Button
				size="sm"
				variant="ghost"
				icon={Play}
				aria-label="Resume {task.name}"
				tooltip="Resume"
				onclick={() => uploads.resume(task)}
			/>
		{:else if task.status === 'failed' && task.file}
			<Button
				size="sm"
				variant="ghost"
				icon={RotateCw}
				aria-label="Retry {task.name}"
				tooltip="Retry"
				onclick={() => uploads.resume(task)}
			/>
		{/if}
		{#if task.status !== 'finishing'}
			<Button
				size="sm"
				variant="ghost"
				icon={X}
				aria-label={task.status === 'done' || task.status === 'failed'
					? `Remove ${task.name} from the list`
					: `Cancel upload of ${task.name}`}
				tooltip={task.status === 'done' || task.status === 'failed'
					? 'Remove from list'
					: task.status === 'interrupted'
						? 'Discard'
						: 'Cancel upload'}
				onclick={() => uploads.remove(task)}
			/>
		{/if}
	</div>
</li>
