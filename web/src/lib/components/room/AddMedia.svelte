<script lang="ts">
	/**
	 * Add media (DESIGN §6.6): paste a link → resolve (debounced) → preview with source badge →
	 * Play now / Add to queue. Enter = Add to queue while something plays, Play now when idle.
	 * `bar`: the desktop add-bar (preview floats above it); `stacked`: the phone sheet and the
	 * Queue tab (preview inline below).
	 */
	import Download from '@lucide/svelte/icons/download';
	import Library from '@lucide/svelte/icons/library';
	import Link2 from '@lucide/svelte/icons/link-2';
	import ListPlus from '@lucide/svelte/icons/list-plus';
	import Play from '@lucide/svelte/icons/play';
	import TriangleAlert from '@lucide/svelte/icons/triangle-alert';
	import X from '@lucide/svelte/icons/x';
	import { errorMessage, media as mediaApi, type QueueAddMode, type ResolveResult } from '#lib/api';
	import { Badge, Button, Input, Spinner, toast } from '#lib/ui';
	import { session } from '#lib/session.svelte.ts';
	import { asUrl } from '#lib/room/chat.ts';
	import type { RoomStore } from '#lib/room/room.svelte.ts';
	import MediaThumb, { SOURCE_LABEL } from './MediaThumb.svelte';

	type Props = {
		store: RoomStore;
		variant?: 'bar' | 'stacked';
		onLibrary: () => void;
		/** After something was added (e.g. close the sheet). */
		onAdded?: () => void;
		class?: string;
	};
	let { store, variant = 'bar', onLibrary, onAdded, class: klass = '' }: Props = $props();

	let value = $state('');
	let result = $state<ResolveResult | null>(null);
	let resolving = $state(false);
	let error = $state<string | null>(null);
	let ctrl: AbortController | null = null;
	let timer: ReturnType<typeof setTimeout> | null = null;

	const reason = $derived(store.lockReason('queue'));
	const idle = $derived(!store.playback.media);
	const url = $derived(asUrl(value));
	const canDownload = $derived(session.can('download'));
	/** Guests may queue links when allowed, but not ask the server about them (PRODUCTION §3.3). */
	const guest = $derived(!!session.user?.guest);

	async function resolve(u: string) {
		ctrl?.abort();
		const c = (ctrl = new AbortController());
		resolving = true;
		error = null;
		try {
			const r = await mediaApi.resolveMedia(u, c.signal);
			if (c.signal.aborted) return;
			result = r;
		} catch (e) {
			if (c.signal.aborted) return;
			result = null;
			error = errorMessage(e, 'That link can’t be played.');
		} finally {
			if (ctrl === c) resolving = false;
		}
	}

	function onInput() {
		if (timer) clearTimeout(timer);
		result = null;
		error = null;
		const u = asUrl(value);
		if (!u) {
			ctrl?.abort();
			resolving = false;
			return;
		}
		if (!guest) timer = setTimeout(() => void resolve(u), 350);
	}

	function onPaste(e: ClipboardEvent) {
		const text = e.clipboardData?.getData('text') ?? '';
		const u = asUrl(text);
		if (!u) return;
		e.preventDefault();
		value = u;
		if (timer) clearTimeout(timer);
		if (!guest) void resolve(u);
	}

	function reset() {
		value = '';
		result = null;
		error = null;
		resolving = false;
		ctrl?.abort();
		if (timer) clearTimeout(timer);
	}

	function add(mode: QueueAddMode) {
		const u = url;
		if (!u) {
			error = value.trim() ? 'Paste a full link starting with http:// or https://' : null;
			return;
		}
		if (!store.addUrl(u, mode)) return;
		if (mode === 'last' && !idle) toast.success('Added to queue');
		reset();
		onAdded?.();
	}

	const downloadHref = $derived(url ? `/downloads?url=${encodeURIComponent(url)}` : '/downloads');
</script>

{#snippet preview()}
	{#if result}
		{@const m = result.media}
		<div class="flex flex-col gap-3 sm:flex-row sm:items-center" data-testid="add-preview">
			<div class="flex min-w-0 flex-1 items-center gap-3">
				<MediaThumb thumbnail={m.thumbnail} kind={m.kind} duration={m.duration} class="w-20" />
				<div class="min-w-0 flex-1">
					<p class="truncate text-base font-medium" title={m.title}>{m.title}</p>
					<div class="mt-1 flex items-center gap-1.5">
						<Badge
							tone={m.source === 'youtube' ? 'danger' : m.source === 'file' ? 'accent' : 'info'}
						>
							{SOURCE_LABEL[m.source]}
						</Badge>
						<Badge>{m.kind === 'audio' ? 'Audio' : 'Video'}</Badge>
					</div>
				</div>
			</div>
			<div class="flex shrink-0 gap-2 [&>*]:flex-1 sm:[&>*]:flex-none">
				<Button
					size="sm"
					icon={Play}
					variant={idle ? 'primary' : 'secondary'}
					onclick={() => add('now')}
				>
					Play now
				</Button>
				<Button
					size="sm"
					icon={ListPlus}
					variant={idle ? 'secondary' : 'primary'}
					onclick={() => add('last')}
				>
					Add to queue
				</Button>
			</div>
		</div>
		{#if !result.embeddable}
			<div
				class="mt-3 flex flex-col gap-2 rounded-control bg-warn/10 p-2.5 text-sm text-warn sm:flex-row sm:items-center"
			>
				<p class="flex flex-1 items-start gap-2">
					<TriangleAlert size={16} strokeWidth={1.75} class="mt-px shrink-0" aria-hidden="true" />
					This looks like a web page, not a media file. It may not play.
				</p>
				{#if canDownload}
					<Button size="sm" icon={Download} href={downloadHref}>Download to library</Button>
				{/if}
			</div>
		{/if}
	{:else if error}
		<p class="text-sm text-danger" role="alert">{error}</p>
	{/if}
{/snippet}

<div class={['relative', klass]} data-testid="add-media">
	{#if variant === 'bar' && (result || error)}
		<div
			class="absolute inset-x-0 bottom-full z-20 mb-2 animate-pop-in rounded-card border border-line bg-surface p-3 shadow-float"
		>
			{@render preview()}
		</div>
	{/if}

	<form
		class="flex items-center gap-2"
		onsubmit={(e) => {
			e.preventDefault();
			add(idle ? 'now' : 'last');
		}}
	>
		<Input
			bind:value
			icon={Link2}
			type="url"
			inputmode="url"
			autocomplete="off"
			spellcheck={false}
			enterkeyhint="go"
			disabled={!!reason}
			placeholder={reason ?? 'Paste a link to play or queue…'}
			aria-label="Media link"
			oninput={onInput}
			onpaste={onPaste}
			onkeydown={(e) => e.key === 'Escape' && reset()}
		>
			{#snippet trailing()}
				{#if resolving}
					<span class="flex size-10 items-center justify-center text-muted">
						<Spinner size={16} />
					</span>
				{:else if value}
					<Button variant="ghost" size="sm" icon={X} aria-label="Clear" onclick={reset} />
				{/if}
			{/snippet}
		</Input>
		{#if !guest}
			<Button
				icon={Library}
				disabledReason={reason}
				onclick={onLibrary}
				class={variant === 'stacked' ? 'max-sm:hidden' : ''}
			>
				Library
			</Button>
		{/if}
		{#if variant === 'bar' || guest}
			<Button type="submit" variant="primary" disabledReason={reason} disabled={!value.trim()}>
				Add
			</Button>
		{/if}
	</form>

	{#if variant === 'stacked' && (result || error)}
		<div class="mt-3">{@render preview()}</div>
	{/if}
</div>
