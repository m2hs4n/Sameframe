<script lang="ts">
	import ChevronDown from '@lucide/svelte/icons/chevron-down';
	import CircleAlert from '@lucide/svelte/icons/circle-alert';
	import CircleCheck from '@lucide/svelte/icons/circle-check';
	import Pause from '@lucide/svelte/icons/pause';
	import Play from '@lucide/svelte/icons/play';
	import Upload from '@lucide/svelte/icons/upload';
	import X from '@lucide/svelte/icons/x';
	import { MediaQuery } from 'svelte/reactivity';
	import { Button, Progress, toast } from '#lib/ui';
	import { formatSpeed, plural } from '#lib/format.ts';
	import { shortEta } from '#lib/upload/plan.ts';
	import { session } from '#lib/session.svelte.ts';
	import { uploads, type UploadTask } from '#lib/upload/uploads.svelte.ts';
	import UploadRow from './UploadRow.svelte';

	/*
	 * Docked bottom-right on ≥ md, a bottom sheet above the tab bar on phones (DESIGN §5.4).
	 * Lives in the app shell so it persists across pages; the queue itself is a singleton.
	 */

	$effect(() => {
		const id = session.user?.id;
		if (id) uploads.attach(id);
	});

	const sheet = new MediaQuery('max-width: 767.98px', false);
	const s = $derived(uploads.summary);
	const visible = $derived(s.count > 0);

	// A 1 s clock while something waits to retry (for the countdown).
	let now = $state(Date.now());
	const ticking = $derived(uploads.tasks.some((t) => t.status === 'retrying'));
	$effect(() => {
		if (!ticking) return;
		now = Date.now();
		const id = setInterval(() => (now = Date.now()), 1000);
		return () => clearInterval(id);
	});

	const title = $derived.by(() => {
		if (s.active) return `Uploading ${plural(s.active, 'file')}`;
		if (s.interrupted) return `${plural(s.interrupted, 'upload')} interrupted`;
		if (s.paused) return `${plural(s.paused, 'upload')} paused`;
		if (s.failed && s.done) return `${s.done} uploaded, ${s.failed} failed`;
		if (s.failed) return `${plural(s.failed, 'upload')} failed`;
		return `${plural(s.done, 'upload')} complete`;
	});

	const subtitle = $derived.by(() => {
		if (s.active) {
			const parts = [`${Math.floor(s.progress * 100)}%`];
			if (s.speed) parts.push(formatSpeed(s.speed));
			const eta = shortEta(s.eta);
			if (eta) parts.push(eta);
			if (s.paused) parts.push(`${s.paused} paused`);
			return parts.join(' · ');
		}
		if (s.interrupted) return 'Pick the files again to resume.';
		if (s.paused) return 'Resume when you’re ready.';
		return null;
	});

	const HeaderIcon = $derived(
		s.active || s.paused || s.interrupted ? Upload : s.failed ? CircleAlert : CircleCheck
	);
	const headerTone = $derived(
		s.active ? 'text-accent' : s.failed ? 'text-danger' : s.paused ? 'text-muted' : 'text-ok'
	);
	const pausable = $derived(uploads.tasks.some((t) => t.canPause));
	const finished = $derived(s.done + s.failed);

	// File picker for resuming an interrupted upload after a reload.
	let picker = $state<HTMLInputElement | null>(null);
	let picking: UploadTask | null = null;
	function pick(task: UploadTask) {
		picking = task;
		picker?.click();
	}
	function picked(e: Event & { currentTarget: HTMLInputElement }) {
		const file = e.currentTarget.files?.[0];
		e.currentTarget.value = '';
		if (!file || !picking) return;
		if (!uploads.resumeWith(picking, file)) {
			toast.error(`That isn’t “${picking.name}”. Pick the same file to resume.`);
		}
		picking = null;
	}

	// Keep toasts above the tray and let pages reserve room for it (`--upload-tray-space`).
	let height = $state(0);
	$effect(() => {
		const root = document.documentElement;
		if (!visible) {
			root.style.removeProperty('--toast-offset');
			root.style.removeProperty('--upload-tray-space');
			return;
		}
		const base = sheet.current ? 56 + 12 : 16;
		root.style.setProperty('--toast-offset', `${base + height + 8}px`);
		root.style.setProperty('--upload-tray-space', `${height + 16}px`);
		return () => {
			root.style.removeProperty('--toast-offset');
			root.style.removeProperty('--upload-tray-space');
		};
	});

	const listId = 'upload-tray-list';
</script>

<input bind:this={picker} type="file" class="hidden" onchange={picked} tabindex="-1" />

{#if visible}
	<section
		aria-label="Uploads"
		bind:offsetHeight={height}
		class={[
			'upload-tray fixed z-30 flex animate-pop-in flex-col overflow-hidden border-line bg-surface shadow-float',
			// phone: a sheet docked on top of the bottom tab bar
			'inset-x-0 bottom-[calc(56px+env(safe-area-inset-bottom))] rounded-t-sheet border-t',
			// ≥ md: a card docked bottom-right
			'md:inset-x-auto md:right-4 md:bottom-4 md:w-[400px] md:rounded-card md:border'
		]}
	>
		<header class="flex items-center gap-1 py-1 pr-2 pl-1">
			<button
				type="button"
				class="flex min-h-12 min-w-0 flex-1 items-center gap-3 rounded-control px-3 text-left hover:bg-surface-2"
				aria-expanded={uploads.expanded}
				aria-controls={listId}
				onclick={() => (uploads.expanded = !uploads.expanded)}
			>
				<HeaderIcon
					size={18}
					strokeWidth={1.75}
					class={['shrink-0', headerTone]}
					aria-hidden="true"
				/>
				<span class="flex min-w-0 flex-1 flex-col">
					<span class="truncate text-base font-semibold">{title}</span>
					{#if subtitle}
						<span class="truncate text-sm text-muted tabular">{subtitle}</span>
					{/if}
				</span>
				<ChevronDown
					size={18}
					strokeWidth={1.75}
					class={[
						'shrink-0 text-muted transition-transform duration-150',
						!uploads.expanded && 'rotate-180'
					]}
					aria-hidden="true"
				/>
				<span class="sr-only">{uploads.expanded ? 'Collapse' : 'Expand'} uploads</span>
			</button>
			{#if !s.active && !s.paused && !s.interrupted}
				<Button
					variant="ghost"
					size="sm"
					icon={X}
					aria-label="Close uploads"
					tooltip="Close"
					onclick={() => uploads.clearFinished()}
				/>
			{/if}
		</header>

		{#if s.active}
			<Progress value={s.progress} size="xs" label="Overall upload progress" class="rounded-none" />
		{/if}

		{#if uploads.expanded}
			<ul
				id={listId}
				class="max-h-[min(40dvh,320px)] divide-y divide-line overflow-y-auto overscroll-contain border-t border-line md:max-h-[min(50dvh,420px)]"
			>
				{#each uploads.tasks as task (task.key)}
					<UploadRow {task} {now} onpick={pick} />
				{/each}
			</ul>
			{#if pausable || s.paused || finished}
				<footer class="flex items-center justify-end gap-1 border-t border-line px-2 py-1.5">
					{#if finished && (s.active || s.paused || s.interrupted)}
						<Button variant="ghost" size="sm" onclick={() => uploads.clearFinished()}>
							Clear finished
						</Button>
					{/if}
					<span class="flex-1"></span>
					{#if s.paused}
						<Button variant="ghost" size="sm" icon={Play} onclick={() => uploads.resumeAll()}>
							Resume all
						</Button>
					{/if}
					{#if pausable}
						<Button variant="ghost" size="sm" icon={Pause} onclick={() => uploads.pauseAll()}>
							Pause all
						</Button>
					{/if}
				</footer>
			{/if}
		{/if}
	</section>
{/if}
