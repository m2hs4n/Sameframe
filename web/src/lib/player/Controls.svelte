<script lang="ts">
	/**
	 * The control bar for every media source, YouTube included (DESIGN §6.4, §8.1). Transport
	 * controls (play, seek, rate) are room commands and need `control`; volume, captions, PiP and
	 * fullscreen are local.
	 */
	import Captions from '@lucide/svelte/icons/captions';
	import Lock from '@lucide/svelte/icons/lock';
	import Maximize from '@lucide/svelte/icons/maximize';
	import Minimize from '@lucide/svelte/icons/minimize';
	import Pause from '@lucide/svelte/icons/pause';
	import PictureInPicture2 from '@lucide/svelte/icons/picture-in-picture-2';
	import Play from '@lucide/svelte/icons/play';
	import Volume1 from '@lucide/svelte/icons/volume-1';
	import Volume2 from '@lucide/svelte/icons/volume-2';
	import VolumeX from '@lucide/svelte/icons/volume-x';
	import type { Snippet } from 'svelte';
	import { Button, Menu, Slider, type MenuEntry } from '#lib/ui';
	import { formatDuration } from '#lib/format.ts';

	type Props = {
		playing: boolean;
		time: number;
		duration: number | null;
		buffered: [number, number][];
		rate: number;
		volume: number;
		muted: boolean;
		/** Reason transport controls are locked, or null. */
		lockReason: string | null;
		fullscreen: boolean;
		pip: boolean;
		pipSupported: boolean;
		/** A live stream: no seek bar, a "Live" badge instead of the time. */
		live?: boolean;
		/** Rates the player offers (YouTube); null = the default list. */
		rates?: number[] | null;
		/** Captions toggle state, or null when the media has none to toggle. */
		captions?: { on: boolean } | null;
		onCaptions?: (on: boolean) => void;
		onTogglePlay: () => void;
		onSeek: (seconds: number) => void;
		onRate: (rate: number) => void;
		onVolume: (volume: number) => void;
		onToggleMute: () => void;
		onFullscreen: () => void;
		onPip: () => void;
		/** Dragging / menu open — the parent keeps the bar visible meanwhile. */
		busy?: boolean;
		/** Extra buttons before captions / PiP / fullscreen (e.g. reactions). */
		extra?: Snippet;
		/** Sameframe's subtitle button and menu (HTML5 video), in place of the captions toggle. */
		cc?: Snippet;
	};

	let {
		playing,
		time,
		duration,
		buffered,
		rate,
		volume,
		muted,
		lockReason,
		fullscreen,
		pip,
		pipSupported,
		live = false,
		rates = null,
		captions = null,
		onCaptions,
		onTogglePlay,
		onSeek,
		onRate,
		onVolume,
		onToggleMute,
		onFullscreen,
		onPip,
		busy = $bindable(false),
		extra,
		cc
	}: Props = $props();

	const RATES = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2];
	const rateList = $derived(rates?.length ? rates : RATES);

	let drag = $state<number | null>(null);
	/** A pointer is down on the seek bar. bits-ui also reports programmatic value updates via
	 *  onValueChange, so only pointer drags may take over the displayed value. */
	let pointerDown = false;
	let hover = $state<{ x: number; t: number } | null>(null);
	let bar = $state<HTMLDivElement | null>(null);
	let rateOpen = $state(false);

	$effect(() => {
		busy = drag !== null || rateOpen;
	});

	const max = $derived(duration && duration > 0 ? duration : Math.max(time, 1));
	const shown = $derived(drag ?? Math.min(time, max));
	const VolumeIcon = $derived(muted || volume === 0 ? VolumeX : volume < 0.5 ? Volume1 : Volume2);
	const rateLabel = $derived(`${rate}×`);

	const rateItems = $derived<MenuEntry[]>([
		{ heading: 'Playback speed (everyone)' },
		...rateList.map((r) => ({
			label: r === 1 ? 'Normal' : `${r}×`,
			checked: r === rate,
			onSelect: () => onRate(r)
		}))
	]);

	function hoverAt(e: PointerEvent) {
		if (!bar || !duration) return;
		const r = bar.getBoundingClientRect();
		const f = Math.min(1, Math.max(0, (e.clientX - r.left) / r.width));
		hover = { x: f * r.width, t: f * duration };
	}

	const bubble = $derived.by(() => {
		if (drag !== null && bar && max > 0) return { x: (drag / max) * bar.clientWidth, t: drag };
		return hover;
	});
</script>

<svelte:window
	onpointerup={() =>
		setTimeout(() => {
			// Released without a commit (e.g. outside the bar): drop the preview.
			pointerDown = false;
			drag = null;
		}, 0)}
/>

<div class="flex flex-col gap-0.5 px-2 pt-3 pb-1 sm:px-3 sm:pt-6">
	<!-- Seek bar (none for live streams) -->
	{#if !live}
		<div
			bind:this={bar}
			data-testid="seek-bar"
			class="relative"
			role="presentation"
			onpointermove={hoverAt}
			onpointerdown={() => (pointerDown = true)}
			onpointerleave={() => (hover = null)}
		>
			{#if bubble && duration}
				<span
					class="pointer-events-none absolute bottom-full mb-1 -translate-x-1/2 rounded-[6px] bg-black/85 px-1.5 py-0.5 text-xs font-medium text-white tabular"
					style:left="clamp(24px, {bubble.x}px, calc(100% - 24px))"
				>
					{formatDuration(bubble.t)}
				</span>
			{/if}
			<Slider
				label="Seek"
				value={shown}
				min={0}
				{max}
				step={0.1}
				{buffered}
				onMedia
				disabled={!!lockReason || !duration}
				valueText="{formatDuration(shown)} of {formatDuration(duration)}"
				onValueChange={(v) => {
					if (pointerDown) drag = v;
				}}
				onValueCommit={(v) => {
					drag = null;
					pointerDown = false;
					onSeek(v);
				}}
			/>
			{#if lockReason}
				<span class="sr-only">{lockReason}</span>
			{/if}
		</div>
	{/if}

	<div class="flex items-center gap-0.5 sm:gap-1">
		<span class="relative">
			<Button
				variant="media"
				icon={playing ? Pause : Play}
				aria-label={playing ? 'Pause' : 'Play'}
				aria-keyshortcuts="k"
				disabledReason={lockReason}
				onclick={onTogglePlay}
			/>
			{#if lockReason}
				<Lock
					size={11}
					strokeWidth={2.25}
					class="pointer-events-none absolute right-1 bottom-1 text-white"
					aria-hidden="true"
				/>
			{/if}
		</span>

		<span class="relative">
			<Button
				variant="media"
				icon={VolumeIcon}
				aria-label={muted ? 'Unmute' : 'Mute'}
				aria-keyshortcuts="m"
				onclick={onToggleMute}
			/>
		</span>
		<div class="hidden w-20 items-center pr-2 sm:flex">
			<Slider
				label="Volume"
				size="sm"
				onMedia
				value={muted ? 0 : volume}
				min={0}
				max={1}
				step={0.01}
				valueText="{Math.round((muted ? 0 : volume) * 100)}%"
				onValueChange={onVolume}
			/>
		</div>

		{#if live}
			<span
				class="ml-1 inline-flex items-center gap-1.5 rounded-full bg-danger px-2 py-0.5 text-xs font-semibold tracking-wide text-white uppercase"
				data-testid="live-badge"
			>
				<span class="size-1.5 rounded-full bg-white" aria-hidden="true"></span>
				Live
			</span>
		{:else}
			<span class="ml-1 text-sm whitespace-nowrap text-white/90 tabular">
				{formatDuration(shown)}<span class="text-white/55">&nbsp;/ {formatDuration(duration)}</span>
			</span>
		{/if}

		<span class="flex-1"></span>

		{#if lockReason}
			<span class="relative">
				<Button variant="media" size="sm" disabledReason={lockReason} aria-label="Playback speed">
					{rateLabel}
				</Button>
			</span>
		{:else}
			<Menu items={rateItems} label="Playback speed" side="top" bind:open={rateOpen}>
				{#snippet trigger(props)}
					<Button {...props} variant="media" size="sm" aria-label="Playback speed {rateLabel}">
						{rateLabel}
					</Button>
				{/snippet}
			</Menu>
		{/if}

		{@render extra?.()}

		{@render cc?.()}
		{#if captions}
			<Button
				variant="media"
				icon={Captions}
				aria-label={captions.on ? 'Turn captions off' : 'Turn captions on'}
				aria-pressed={captions.on}
				aria-keyshortcuts="c"
				onclick={() => onCaptions?.(!captions.on)}
				class={captions.on ? 'text-accent' : ''}
			/>
		{/if}
		{#if pipSupported}
			<Button
				variant="media"
				icon={PictureInPicture2}
				aria-label={pip ? 'Exit picture-in-picture' : 'Picture-in-picture'}
				aria-pressed={pip}
				onclick={onPip}
				class="max-sm:hidden"
			/>
		{/if}
		<Button
			variant="media"
			icon={fullscreen ? Minimize : Maximize}
			aria-label={fullscreen ? 'Exit full screen' : 'Full screen'}
			aria-keyshortcuts="f"
			onclick={onFullscreen}
		/>
	</div>
</div>
