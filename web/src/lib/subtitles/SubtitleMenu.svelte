<script lang="ts">
	/**
	 * The CC button and its menu (DESIGN §9.2): Off, the film's tracks, a file from this device,
	 * "Add to this film…" for people who may edit the film, and the display options. A popover on
	 * desktop, a bottom sheet on phones; portaled through the player layer, so it works in
	 * fullscreen and in the fill-window fallback. Every choice here is this viewer's own.
	 */
	import Captions from '@lucide/svelte/icons/captions';
	import Check from '@lucide/svelte/icons/check';
	import ChevronLeft from '@lucide/svelte/icons/chevron-left';
	import ChevronRight from '@lucide/svelte/icons/chevron-right';
	import FileUp from '@lucide/svelte/icons/file-up';
	import Minus from '@lucide/svelte/icons/minus';
	import Plus from '@lucide/svelte/icons/plus';
	import Upload from '@lucide/svelte/icons/upload';
	import { library } from '#lib/api';
	import { Button, Popover, Segmented, Select, Slider, Spinner } from '#lib/ui';
	import type { SubtitleController } from './controller.svelte';
	import { encodingOptions, encodingValue } from './decode';
	import { trackTitles } from './lang';
	import { OFFSET_LIMIT, type SubBackground, type SubSize } from './prefs';

	type Props = {
		subs: SubtitleController;
		/** The viewer may add tracks to this film (owner, `canManageLibrary`, admin). */
		canEdit: boolean;
		open?: boolean;
		/** Called when the menu opens (e.g. to look up editing rights). */
		onOpen?: () => void;
	};
	let { subs, canEdit, open = $bindable(false), onOpen }: Props = $props();

	let view = $state<'main' | 'options'>('main');
	let busy = $state<'local' | 'upload' | null>(null);
	let problem = $state<string | null>(null);
	let localInput = $state<HTMLInputElement | null>(null);
	let uploadInput = $state<HTMLInputElement | null>(null);

	$effect(() => {
		if (open) {
			view = 'main';
			problem = null;
		}
	});

	const titles = $derived(trackTitles(subs.tracks));
	const active = $derived(subs.active);
	const activeId = $derived(active?.kind === 'track' ? active.track.id : null);
	const local = $derived(active?.kind === 'local' ? active.file : null);
	const offsetText = $derived(
		`${subs.offset > 0 ? '+' : subs.offset < 0 ? '−' : ''}${Math.abs(subs.offset).toFixed(1)} s`
	);

	const SIZES: { value: SubSize; label: string }[] = [
		{ value: 'S', label: 'S' },
		{ value: 'M', label: 'M' },
		{ value: 'L', label: 'L' },
		{ value: 'XL', label: 'XL' }
	];
	const BACKGROUNDS: { value: SubBackground; label: string }[] = [
		{ value: 'none', label: 'None' },
		{ value: 'dim', label: 'Dim' },
		{ value: 'solid', label: 'Solid' }
	];

	async function openLocal(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		input.value = '';
		if (!file) return;
		busy = 'local';
		problem = null;
		try {
			await subs.openLocal(file);
		} catch (err) {
			problem = err instanceof Error ? err.message : 'This file couldn’t be read.';
		} finally {
			busy = null;
		}
	}

	async function addToFilm(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		input.value = '';
		const fileId = subs.fileId;
		if (!file || !fileId) return;
		busy = 'upload';
		problem = null;
		try {
			const res = await library.uploadSubtitle(fileId, file, { filename: file.name });
			subs.adopt(res.subtitle);
			subs.select(res.subtitle);
		} catch (err) {
			problem = library.subtitleErrorMessage(err);
		} finally {
			busy = null;
		}
	}

	const rowClass =
		'flex min-h-11 w-full items-center gap-3 rounded-[6px] px-2.5 py-1.5 text-left text-base outline-none transition-colors duration-100 hover:bg-surface-2 focus-visible:bg-surface-2 focus-visible:outline-2 focus-visible:outline-offset-[-2px] focus-visible:outline-accent sm:min-h-9 disabled:cursor-not-allowed disabled:opacity-50';
</script>

<Popover
	bind:open
	label="Subtitles"
	side="top"
	align="end"
	class="p-1.5 sm:w-80"
	onOpenChange={(o) => o && onOpen?.()}
>
	{#snippet trigger(props)}
		<Button
			{...props}
			variant="media"
			icon={Captions}
			aria-label={subs.on ? 'Subtitles (on)' : 'Subtitles'}
			aria-keyshortcuts="c"
			data-testid="cc-button"
			data-on={subs.on || undefined}
			class={subs.on ? 'bg-white/15 text-accent' : ''}
		/>
	{/snippet}

	<div data-testid="cc-menu">
		{#if view === 'main'}
			<div role="radiogroup" aria-label="Subtitle track" class="flex flex-col">
				<button
					type="button"
					role="radio"
					aria-checked={!active}
					class={rowClass}
					onclick={() => subs.select(null)}
				>
					<span class="flex-1">Off</span>
					{#if !active}<Check
							size={16}
							strokeWidth={2}
							class="text-accent"
							aria-hidden="true"
						/>{/if}
				</button>
				{#each titles as t (t.id)}
					{@const track = subs.tracks.find((x) => x.id === t.id)}
					<button
						type="button"
						role="radio"
						aria-checked={activeId === t.id}
						class={rowClass}
						data-testid="cc-track"
						onclick={() => track && subs.select(track)}
					>
						<span class="flex min-w-0 flex-1 flex-col">
							<span class="truncate" dir="auto" lang={t.lang ?? undefined}>{t.title}</span>
							{#if t.detail || t.hint}
								<span class="truncate text-sm text-muted" dir="auto">
									{[t.detail, t.hint].filter(Boolean).join(' · ')}
								</span>
							{/if}
						</span>
						{#if activeId === t.id}
							{#if subs.loading}
								<Spinner size={14} label="Loading subtitles" />
							{:else}
								<Check size={16} strokeWidth={2} class="text-accent" aria-hidden="true" />
							{/if}
						{/if}
					</button>
				{/each}
				{#if local}
					<button type="button" role="radio" aria-checked="true" class={rowClass}>
						<span class="flex min-w-0 flex-1 flex-col">
							<span class="truncate" dir="auto">{local.name}</span>
							<span class="text-sm text-muted">From this device · only you</span>
						</span>
						<Check size={16} strokeWidth={2} class="text-accent" aria-hidden="true" />
					</button>
					<label class="flex items-center gap-2 px-2.5 pt-1 pb-2 text-sm text-muted">
						<span class="shrink-0">Encoding</span>
						<Select
							size="sm"
							value={encodingValue(local.encoding)}
							options={encodingOptions(local.encoding)}
							aria-label="Encoding"
							data-testid="cc-local-encoding"
							onchange={(e) => subs.setLocalEncoding((e.currentTarget as HTMLSelectElement).value)}
						/>
					</label>
				{/if}
				{#if !subs.tracks.length && !local}
					<p class="px-2.5 py-1.5 text-sm text-muted">This film has no subtitles yet.</p>
				{/if}
			</div>

			{#if subs.error}
				<p class="px-2.5 py-1 text-sm text-danger" role="alert">{subs.error}</p>
			{/if}
			{#if problem}
				<p class="px-2.5 py-1 text-sm text-danger" role="alert" data-testid="cc-problem">
					{problem}
				</p>
			{/if}

			<div class="mx-1.5 my-1 h-px bg-line" role="separator"></div>

			<button
				type="button"
				class={rowClass}
				disabled={!!busy}
				onclick={() => localInput?.click()}
				data-testid="cc-open-local"
			>
				<FileUp size={16} strokeWidth={1.75} aria-hidden="true" class="text-muted" />
				<span class="flex-1">Open a file from this device…</span>
				{#if busy === 'local'}<Spinner size={14} label="Opening" />{/if}
			</button>
			<input
				bind:this={localInput}
				type="file"
				accept=".srt,.vtt"
				class="hidden"
				data-testid="cc-local-input"
				onchange={openLocal}
			/>
			{#if canEdit && subs.fileId}
				<button
					type="button"
					class={rowClass}
					disabled={!!busy}
					onclick={() => uploadInput?.click()}
					data-testid="cc-add"
				>
					<Upload size={16} strokeWidth={1.75} aria-hidden="true" class="text-muted" />
					<span class="flex flex-1 flex-col">
						<span>{busy === 'upload' ? 'Adding…' : 'Add to this film…'}</span>
						<span class="text-sm text-muted">Saved for everyone</span>
					</span>
					{#if busy === 'upload'}<Spinner size={14} label="Adding" />{/if}
				</button>
				<input
					bind:this={uploadInput}
					type="file"
					accept=".srt,.vtt,.ass,.ssa"
					class="hidden"
					data-testid="cc-add-input"
					onchange={addToFilm}
				/>
			{/if}
			<button
				type="button"
				class={rowClass}
				onclick={() => (view = 'options')}
				data-testid="cc-options"
			>
				<span class="flex-1">Options</span>
				<span class="text-sm text-muted">{subs.style.size} · {offsetText}</span>
				<ChevronRight size={16} strokeWidth={1.75} aria-hidden="true" class="text-muted" />
			</button>
		{:else}
			<div class="flex flex-col gap-3 px-1.5 pb-1.5" data-testid="cc-options-panel">
				<button
					type="button"
					class="-mx-1.5 flex h-9 items-center gap-1 rounded-[6px] px-1.5 text-sm font-medium text-muted hover:bg-surface-2 hover:text-text"
					onclick={() => (view = 'main')}
				>
					<ChevronLeft size={16} strokeWidth={1.75} aria-hidden="true" />
					Subtitle options
				</button>
				<div class="flex flex-col gap-1.5">
					<span class="text-sm font-medium" id="cc-size">Text size</span>
					<Segmented
						label="Text size"
						size="sm"
						block
						value={subs.style.size}
						options={SIZES}
						onchange={(v) => subs.setStyle({ size: v })}
					/>
				</div>
				<div class="flex flex-col gap-1.5">
					<span class="text-sm font-medium">Background</span>
					<Segmented
						label="Background"
						size="sm"
						block
						value={subs.style.background}
						options={BACKGROUNDS}
						onchange={(v) => subs.setStyle({ background: v })}
					/>
				</div>
				<div class="flex flex-col gap-1.5">
					<div class="flex items-center justify-between gap-2">
						<span class="text-sm font-medium">Timing</span>
						<Button
							size="sm"
							variant="ghost"
							disabled={subs.offset === 0}
							onclick={() => subs.setOffset(0)}
						>
							Reset
						</Button>
					</div>
					<div class="flex items-center gap-2">
						<Button
							size="sm"
							variant="secondary"
							icon={Minus}
							aria-label="Subtitles 0.1 s earlier"
							onclick={() => subs.setOffset(subs.offset - 0.1)}
						/>
						<span
							class="flex-1 text-center text-base font-medium tabular"
							data-testid="cc-offset"
							aria-live="polite"
						>
							{offsetText}
						</span>
						<Button
							size="sm"
							variant="secondary"
							icon={Plus}
							aria-label="Subtitles 0.1 s later"
							onclick={() => subs.setOffset(subs.offset + 0.1)}
						/>
					</div>
					<Slider
						label="Subtitle timing"
						value={subs.offset}
						min={-OFFSET_LIMIT}
						max={OFFSET_LIMIT}
						step={0.1}
						valueText={offsetText}
						onValueChange={(v) => subs.setOffset(v)}
					/>
					<p class="text-sm text-muted">
						Later (+) if the words come before the voices. Only for you, for this film.
					</p>
				</div>
			</div>
		{/if}
	</div>
</Popover>
