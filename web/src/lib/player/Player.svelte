<script lang="ts">
	/**
	 * The room player (DESIGN §6.4): hosts the adapter chosen by `media.source`, runs the sync
	 * driver, draws the HTML5 control bar and every overlay, and reports status / meta / ended.
	 * One instance lives for the whole room visit; layout changes never remount it.
	 */
	import { onMount, untrack } from 'svelte';
	import Download from '@lucide/svelte/icons/download';
	import Lock from '@lucide/svelte/icons/lock';
	import Music from '@lucide/svelte/icons/music';
	import Play from '@lucide/svelte/icons/play';
	import TriangleAlert from '@lucide/svelte/icons/triangle-alert';
	import VolumeX from '@lucide/svelte/icons/volume-x';
	import WifiOff from '@lucide/svelte/icons/wifi-off';
	import { library, type Media } from '#lib/api';
	import { Button, Spinner } from '#lib/ui';
	import { formatDuration } from '#lib/format.ts';
	import { session } from '#lib/session.svelte.ts';
	import type { RoomStore } from '#lib/room/room.svelte.ts';
	import { SyncDriver, type AutoplayState } from '#lib/room/driver.ts';
	import type { SyncDecision } from '#lib/room/sync.ts';
	import type { PlayerAdapter, PlayerError, PlayerIntent } from './adapter';
	import { Html5Adapter } from './html5';
	import { YouTubeAdapter } from './youtube';
	import Controls from './Controls.svelte';
	import { bindMediaSession, setMediaMetadata, setMediaPlaybackState } from './media-session';
	import { volumePref } from './volume.svelte';

	type Props = {
		store: RoomStore;
		/** `t` shortcut. */
		onTheatre?: () => void;
		/** Fill the whole area (landscape phone) instead of letterboxing a 16:9 box. */
		class?: string;
	};

	let { store, onTheatre, class: klass = '' }: Props = $props();

	const HIDE_AFTER_MS = 2500;
	const SPINNER_AFTER_MS = 400;
	const CHIP_MS = 2000;
	const STRIP_H = 32;

	let box = $state<HTMLDivElement | null>(null);
	let video = $state<HTMLVideoElement | null>(null);
	let ytHost = $state<HTMLDivElement | null>(null);

	let html5: Html5Adapter | null = null;
	let adapter = $state.raw<PlayerAdapter | null>(null);
	let driver: SyncDriver | null = null;
	let offs: (() => void)[] = [];

	let autoplay = $state<AutoplayState>('ok');
	let error = $state<PlayerError | null>(null);
	let errorHint = $state<string | null>(null);

	// Telemetry for the UI (4 Hz).
	let time = $state(0);
	let duration = $state<number | null>(null);
	let buffered = $state<[number, number][]>([]);
	let localBuffering = $state(false);
	let showSpinner = $state(false);
	let muted = $state(volumePref.muted);

	let fullscreen = $state(false);
	let pip = $state(false);
	const pipSupported =
		typeof document !== 'undefined' &&
		'pictureInPictureEnabled' in document &&
		document.pictureInPictureEnabled;

	let controlsVisible = $state(true);
	let controlsBusy = $state(false);
	let hoverControls = $state(false);
	let hideTimer: ReturnType<typeof setTimeout> | null = null;
	let chip = $state<{ id: number; text: string; lock?: boolean } | null>(null);
	let chipTimer: ReturnType<typeof setTimeout> | null = null;

	const media = $derived(store.playback.media);
	const isYouTube = $derived(media?.source === 'youtube');
	const isHtml5 = $derived(!!media && !isYouTube);
	const isAudio = $derived(isHtml5 && media?.kind === 'audio');
	const lockReason = $derived(store.lockReason('control'));
	const reconnecting = $derived(store.connection === 'reconnecting' && store.everJoined);
	const canDownload = $derived(session.can('download'));

	/* ---------------------------------------------------------------------------------- */
	/* Adapter lifecycle                                                                  */
	/* ---------------------------------------------------------------------------------- */

	function detach() {
		driver?.stop();
		driver = null;
		for (const off of offs) off();
		offs = [];
	}

	function attach(a: PlayerAdapter) {
		detach();
		adapter = a;
		a.setVolume(volumePref.volume);
		a.setMuted(volumePref.muted);
		muted = volumePref.muted;
		autoplay = 'ok';
		const mediaId = () => store.playback.media?.id;
		offs.push(
			a.on('error', (e) => {
				error = e;
				void explain(e);
				store.reportStatus('error');
			}),
			a.on('duration', (d) => {
				duration = d;
				const id = mediaId();
				if (id) store.reportMeta(id, d);
			}),
			a.on('ended', () => {
				const id = mediaId();
				if (id) store.reportEnded(id);
			}),
			a.on('intent', onIntent),
			a.on('volume', () => (muted = a.muted))
		);
		driver = new SyncDriver({
			adapter: a,
			getPlayback: () => store.playback,
			serverNow: store.serverNow,
			onDecision,
			onAutoplay: (s) => (autoplay = s)
		});
		driver.start();
	}

	async function switchTo(m: Media | null) {
		error = null;
		errorHint = null;
		time = 0;
		buffered = [];
		duration = m?.duration ?? null;
		setMediaMetadata(m);
		if (!m) {
			detach();
			if (adapter?.kind === 'youtube') adapter.destroy();
			html5?.unload();
			adapter = null;
			return;
		}
		const want = m.source === 'youtube' ? 'youtube' : 'html5';
		if (!adapter || adapter.kind !== want) {
			if (adapter?.kind === 'youtube') adapter.destroy();
			else html5?.unload();
			if (want === 'youtube') attach(new YouTubeAdapter(ytHost!));
			else attach(html5!);
		}
		driver?.resetMemory();
		await adapter!.load(m);
	}

	const mediaId = $derived(media?.id ?? null);
	let mounted = $state(false);
	$effect(() => {
		void mediaId;
		if (!mounted) return;
		untrack(() => void switchTo(store.playback.media));
	});

	onMount(() => {
		html5 = new Html5Adapter(video!);
		mounted = true;

		const offPlayback = store.onPlayback(() => driver?.kick());
		const ui = setInterval(updateUi, 250);
		const offSession = bindMediaSession({
			play: () => {
				if (!joinIfBlocked()) store.play();
			},
			pause: () => {
				if (!joinIfBlocked()) store.pause(currentPosition());
			},
			seekTo: (s) => store.seek(s),
			seekBy: (d) => store.seekBy(d),
			next: () => store.skip()
		});
		const onFs = () => (fullscreen = document.fullscreenElement === box);
		document.addEventListener('fullscreenchange', onFs);
		const v = video!;
		const onPipIn = () => (pip = true);
		const onPipOut = () => (pip = false);
		v.addEventListener('enterpictureinpicture', onPipIn);
		v.addEventListener('leavepictureinpicture', onPipOut);

		return () => {
			offPlayback();
			clearInterval(ui);
			offSession();
			document.removeEventListener('fullscreenchange', onFs);
			v.removeEventListener('enterpictureinpicture', onPipIn);
			v.removeEventListener('leavepictureinpicture', onPipOut);
			detach();
			if (adapter?.kind === 'youtube') adapter.destroy();
			html5?.destroy();
			if (hideTimer) clearTimeout(hideTimer);
			if (chipTimer) clearTimeout(chipTimer);
		};
	});

	/* ---------------------------------------------------------------------------------- */
	/* Sync telemetry and reports                                                         */
	/* ---------------------------------------------------------------------------------- */

	let spinnerTimer: ReturnType<typeof setTimeout> | null = null;

	function onDecision(d: SyncDecision) {
		const prev = store.sync;
		if (
			prev.state !== d.state ||
			Math.abs((prev.drift ?? 0) - (d.drift ?? 0)) > 0.01 ||
			(prev.target == null) !== (d.target == null)
		) {
			store.sync = { state: d.state, drift: d.drift, target: d.target };
		}
		if (!store.playback.media) return;
		const snap = adapter?.snapshot();
		if (error) store.reportStatus('error');
		else if (!snap?.ready || d.state === 'buffering') store.reportStatus('buffering');
		else store.reportStatus('ready');
	}

	function updateUi() {
		const a = adapter;
		if (!a || !media) return;
		const s = a.snapshot();
		time = s.currentTime;
		if (s.duration != null) duration = s.duration;
		if (a.kind === 'html5') buffered = a.buffered();
		const b = s.buffering || s.seeking || (!s.ready && !error);
		if (b !== localBuffering) {
			localBuffering = b;
			if (spinnerTimer) clearTimeout(spinnerTimer);
			if (b) spinnerTimer = setTimeout(() => (showSpinner = true), SPINNER_AFTER_MS);
			else showSpinner = false;
		}
		setMediaPlaybackState(store.playback.playing, {
			duration: s.duration,
			position: s.currentTime,
			rate: store.playback.rate
		});
	}

	function currentPosition(): number {
		const s = adapter?.snapshot();
		return s?.ready ? s.currentTime : store.position();
	}

	async function explain(e: PlayerError) {
		const m = store.playback.media;
		if (!m) return;
		if (e.kind === 'embed_refused') {
			errorHint = null;
			return;
		}
		if (m.source === 'file') {
			errorHint = 'The file may be damaged or in a format your browser can’t play.';
			if (m.ref) {
				try {
					const f = await library.getFile(m.ref);
					if (f.compat === 'transcode') errorHint = 'Ask the owner to convert it in the library.';
				} catch {
					/* keep the generic hint */
				}
			}
		} else if (m.source === 'hls') {
			errorHint = 'The stream may be offline, or it doesn’t allow playback on other sites.';
		} else if (m.source === 'direct') {
			errorHint =
				'The link may have expired, need a login, or not point to a media file. Downloading it to the library usually works.';
		} else {
			errorHint = e.message;
		}
	}

	/* ---------------------------------------------------------------------------------- */
	/* User intent                                                                        */
	/* ---------------------------------------------------------------------------------- */

	function flash(text: string, lock = false) {
		chip = { id: Date.now(), text, lock };
		if (chipTimer) clearTimeout(chipTimer);
		chipTimer = setTimeout(() => (chip = null), CHIP_MS);
	}

	// "Who did what" from the room.
	$effect(() => {
		const ev = store.event;
		if (ev) untrack(() => flash(ev.text));
	});

	function guard(): boolean {
		if (lockReason) {
			flash(lockReason, true);
			return false;
		}
		return true;
	}

	function onIntent(i: PlayerIntent) {
		if (!store.can('control')) {
			// Snap back to the room state.
			driver?.kick();
			flash(lockReason ?? 'You can’t control playback in this room', true);
			return;
		}
		if (i.type === 'play') store.play(i.position);
		else if (i.type === 'pause') store.pause(i.position);
		else store.seek(i.position);
	}

	/**
	 * While autoplay is blocked (element paused, room playing) a play/pause gesture means "let me
	 * in", not "pause the room": start local playback from the gesture and send nothing.
	 */
	function joinIfBlocked(): boolean {
		if (!media || autoplay !== 'blocked' || !store.playback.playing) return false;
		void driver?.userActivate();
		muted = false;
		return true;
	}

	function togglePlay() {
		if (!media) return;
		if (joinIfBlocked()) return poke();
		if (!guard()) return;
		if (store.playback.playing) store.pause(currentPosition());
		else store.play(currentPosition());
		poke();
	}

	function seekBy(delta: number) {
		if (!media || !guard()) return;
		// Relative to the room's (optimistic) position, so quick repeated presses add up even
		// before the element has finished the previous seek.
		store.seekBy(delta);
		poke();
	}

	function setVolume(v: number) {
		volumePref.set(v, v === 0);
		adapter?.setVolume(v);
		adapter?.setMuted(v === 0);
		muted = v === 0;
		if (v > 0 && autoplay !== 'ok') void driver?.userActivate();
	}

	/** Unmute; after the slider went to 0 the volume comes back audible. */
	function unmute() {
		volumePref.set(volumePref.volume || 1, false);
		adapter?.setVolume(volumePref.volume);
		// From the muted-autoplay fallback, the gesture also lets the browser play audibly.
		if (autoplay !== 'ok') void driver?.userActivate();
		else adapter?.setMuted(false);
		muted = false;
	}

	function toggleMute() {
		if (muted) return unmute();
		volumePref.set(volumePref.volume, true);
		adapter?.setMuted(true);
		muted = true;
	}

	async function toggleFullscreen() {
		if (!box) return;
		try {
			if (document.fullscreenElement) await document.exitFullscreen();
			else if (box.requestFullscreen) await box.requestFullscreen({ navigationUI: 'hide' });
			else {
				// iPhone Safari: only the video element can go full screen.
				(
					video as HTMLVideoElement & { webkitEnterFullscreen?: () => void }
				)?.webkitEnterFullscreen?.();
			}
		} catch {
			/* refused */
		}
	}

	async function togglePip() {
		if (!video) return;
		try {
			if (document.pictureInPictureElement) await document.exitPictureInPicture();
			else await video.requestPictureInPicture();
		} catch {
			/* refused (e.g. audio, metadata not loaded) */
		}
	}

	/* ---------------------------------------------------------------------------------- */
	/* Control-bar visibility, pointer and keyboard                                       */
	/* ---------------------------------------------------------------------------------- */

	const keepVisible = $derived(
		!store.playback.playing || controlsBusy || hoverControls || isAudio || !!error
	);

	function poke() {
		controlsVisible = true;
		if (hideTimer) clearTimeout(hideTimer);
		hideTimer = setTimeout(() => {
			if (!keepVisible) controlsVisible = false;
		}, HIDE_AFTER_MS);
	}

	$effect(() => {
		if (keepVisible) controlsVisible = true;
		else untrack(poke);
	});

	let lastPointer: string = 'mouse';
	let clickTimer: ReturnType<typeof setTimeout> | null = null;
	let lastTap = { at: 0, x: 0 };

	function onSurfacePointerDown(e: PointerEvent) {
		lastPointer = e.pointerType;
	}

	function onSurfaceClick(e: MouseEvent) {
		if (lastPointer === 'touch' || lastPointer === 'pen') return;
		if (e.detail > 1) return;
		if (clickTimer) clearTimeout(clickTimer);
		clickTimer = setTimeout(() => {
			clickTimer = null;
			togglePlay();
		}, 220);
	}

	function onSurfaceDblClick() {
		if (lastPointer === 'touch') return;
		if (clickTimer) clearTimeout(clickTimer);
		clickTimer = null;
		void toggleFullscreen();
	}

	function onSurfacePointerUp(e: PointerEvent) {
		if (e.pointerType !== 'touch') return;
		const now = Date.now();
		const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
		const x = (e.clientX - rect.left) / rect.width;
		if (now - lastTap.at < 300 && Math.abs(x - lastTap.x) < 0.2) {
			if (clickTimer) clearTimeout(clickTimer);
			clickTimer = null;
			lastTap = { at: 0, x: 0 };
			if (x < 1 / 3) seekBy(-10);
			else if (x > 2 / 3) seekBy(10);
			return;
		}
		lastTap = { at: now, x };
		if (clickTimer) clearTimeout(clickTimer);
		clickTimer = setTimeout(() => {
			clickTimer = null;
			if (controlsVisible && !keepVisible) {
				controlsVisible = false;
				if (hideTimer) clearTimeout(hideTimer);
			} else poke();
		}, 300);
	}

	function isTyping(el: EventTarget | null): boolean {
		if (!(el instanceof HTMLElement)) return false;
		return (
			el.isContentEditable ||
			el.tagName === 'INPUT' ||
			el.tagName === 'TEXTAREA' ||
			el.tagName === 'SELECT'
		);
	}

	function onKeydown(e: KeyboardEvent) {
		if (e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey || isTyping(e.target)) return;
		// Leave keys alone while a dialog or menu is open.
		if (document.querySelector('[role="dialog"], [role="menu"]')) return;
		const target = e.target as HTMLElement | null;
		const onSlider = target?.getAttribute?.('role') === 'slider';
		const key = e.key.length === 1 ? e.key.toLowerCase() : e.key;
		switch (key) {
			case ' ':
			case 'k':
				if (key === ' ' && target?.closest('button, a, [role="tab"]')) return;
				e.preventDefault();
				togglePlay();
				break;
			case 'ArrowLeft':
			case 'ArrowRight':
				if (onSlider || target?.getAttribute?.('role') === 'tab') return;
				e.preventDefault();
				seekBy(key === 'ArrowLeft' ? -5 : 5);
				break;
			case 'j':
			case 'l':
				e.preventDefault();
				seekBy(key === 'j' ? -10 : 10);
				break;
			case 'ArrowUp':
			case 'ArrowDown':
				if (onSlider || !media) return;
				e.preventDefault();
				setVolume(
					Math.round(
						Math.min(
							1,
							Math.max(0, (muted ? 0 : volumePref.volume) + (key === 'ArrowUp' ? 0.1 : -0.1))
						) * 100
					) / 100
				);
				poke();
				break;
			case 'm':
				e.preventDefault();
				toggleMute();
				poke();
				break;
			case 'f':
				e.preventDefault();
				void toggleFullscreen();
				break;
			case 't':
				if (onTheatre) {
					e.preventDefault();
					onTheatre();
				}
				break;
		}
	}

	const stateLabel = $derived(
		!media
			? ''
			: store.playback.playing
				? `Playing · ${formatDuration(time)}`
				: `Paused · ${formatDuration(time)}`
	);
	const idleText = $derived(
		store.can('queue')
			? 'Paste a link below or pick something from the library.'
			: 'Waiting for someone to pick something.'
	);
	const downloadHref = $derived(
		media ? `/downloads?url=${encodeURIComponent(media.url)}` : '/downloads'
	);
	const thumb = $derived(media?.thumbnail ?? null);
	let thumbFailed = $state(false);
	$effect(() => {
		void thumb;
		thumbFailed = false;
	});
</script>

<svelte:window onkeydown={onKeydown} />

<div
	class={[
		'[container-type:size] relative flex size-full flex-col items-center justify-center bg-player',
		klass
	]}
	data-testid="player"
>
	<div
		bind:this={box}
		class={[
			'relative overflow-hidden bg-player select-none',
			!controlsVisible && isHtml5 && 'cursor-none'
		]}
		style:width="min(100cqw, calc((100cqh - {isYouTube ? STRIP_H : 0}px) * 16 / 9))"
		style:aspect-ratio="16 / 9"
		onpointermove={(e) => e.pointerType === 'mouse' && poke()}
		role="presentation"
	>
		<!-- HTML5 element: video and audio both play through it. -->
		<video
			bind:this={video}
			class={['absolute inset-0 size-full object-contain', (!isHtml5 || isAudio) && 'invisible']}
			data-testid="video"
			playsinline
			preload="auto"
			disablepictureinpicture={isAudio}
		></video>

		<!-- YouTube iframe host -->
		<div
			bind:this={ytHost}
			class={['absolute inset-0 [&>iframe]:size-full', !isYouTube && 'hidden']}
			data-testid="youtube"
		></div>

		{#if !media}
			<div class="absolute inset-0 flex flex-col items-center justify-center gap-1 p-6 text-center">
				<p class="text-md font-medium text-white">Nothing playing</p>
				<p class="max-w-xs text-sm text-balance text-white/60">{idleText}</p>
			</div>
		{:else if isAudio}
			<div
				class="pointer-events-none absolute inset-0 flex flex-col items-center justify-center gap-3 px-6 pb-16"
			>
				<div
					class="flex aspect-square h-[min(42cqh,180px)] items-center justify-center overflow-hidden rounded-card bg-surface text-faint"
				>
					{#if thumb && !thumbFailed}
						<img
							src={thumb}
							alt=""
							class="size-full object-cover"
							referrerpolicy="no-referrer"
							onerror={() => (thumbFailed = true)}
						/>
					{:else}
						<Music size={56} strokeWidth={1.25} aria-hidden="true" />
					{/if}
				</div>
				<div class="max-w-[80%] text-center">
					<p class="truncate text-md font-medium text-white">{media.title}</p>
					<p class="truncate text-sm text-white/60">Added by {media.addedBy.name}</p>
				</div>
			</div>
		{/if}

		<!-- Click / tap surface (HTML5 only; YouTube keeps its own UI). -->
		{#if isHtml5}
			<div
				class="absolute inset-0"
				role="presentation"
				onpointerdown={onSurfacePointerDown}
				onpointerup={onSurfacePointerUp}
				onclick={onSurfaceClick}
				ondblclick={onSurfaceDblClick}
			></div>
		{/if}

		<!-- Reconnecting banner -->
		{#if reconnecting}
			<div
				class="absolute inset-x-0 top-0 z-10 flex items-center justify-center gap-2 bg-danger/85 px-3 py-1 text-xs font-medium text-white"
				role="status"
			>
				<WifiOff size={14} strokeWidth={2} aria-hidden="true" />
				Reconnecting… playback continues
				<button type="button" class="underline underline-offset-2" onclick={() => store.retryNow()}>
					Retry now
				</button>
			</div>
		{/if}

		<!-- Autoplay fallbacks -->
		{#if media && autoplay === 'muted'}
			<button
				type="button"
				class={[
					'absolute left-3 z-10 inline-flex h-10 items-center gap-2 rounded-full bg-accent px-4 text-base font-semibold text-accent-ink shadow-float',
					reconnecting ? 'top-9' : 'top-3'
				]}
				onclick={unmute}
			>
				<VolumeX size={18} strokeWidth={2} aria-hidden="true" />
				Tap to unmute
			</button>
		{:else if media && autoplay === 'blocked'}
			<!-- Above the control bar (z-20): its buttons would act on the room, not join it. -->
			<div class="absolute inset-0 z-20 flex items-center justify-center bg-black/50">
				<Button
					variant="primary"
					icon={Play}
					onclick={() => {
						muted = false;
						void driver?.userActivate();
					}}
				>
					Join playback
				</Button>
			</div>
		{/if}

		<!-- Buffering -->
		{#if media && showSpinner && !error && autoplay !== 'blocked'}
			<div
				class="pointer-events-none absolute inset-0 flex items-center justify-center"
				role="status"
			>
				<span class="rounded-full bg-black/55 p-3 text-white">
					<Spinner size={28} label="Buffering" />
				</span>
			</div>
		{/if}

		<!-- Error -->
		{#if media && error}
			<div
				class="absolute inset-0 z-10 flex flex-col items-center justify-center gap-3 bg-black/85 p-6 text-center"
				role="alert"
			>
				<TriangleAlert size={28} strokeWidth={1.75} class="text-warn" aria-hidden="true" />
				{#if error.kind === 'embed_refused'}
					<p class="max-w-sm text-md font-medium text-white">
						The owner of this video doesn’t allow embedding.
					</p>
				{:else}
					<p class="max-w-sm text-md font-medium text-white">
						This media can’t be played in your browser.
					</p>
					{#if errorHint}<p class="max-w-sm text-sm text-balance text-white/70">{errorHint}</p>{/if}
				{/if}
				{#if canDownload && (error.kind === 'embed_refused' || media.source === 'direct' || media.source === 'youtube')}
					<Button href={downloadHref} icon={Download} variant="primary" size="sm">
						Download to library
					</Button>
				{/if}
			</div>
		{/if}

		<!-- Who did what -->
		{#if chip}
			{#key chip.id}
				<div
					class={[
						'pointer-events-none absolute left-3 z-10 inline-flex max-w-[80%] animate-fade-in items-center gap-1.5 rounded-full bg-black/75 px-3 py-1.5 text-sm font-medium text-white transition-[bottom] duration-150',
						isHtml5 && controlsVisible ? 'bottom-24' : 'bottom-3'
					]}
					role="status"
				>
					{#if chip.lock}<Lock size={13} strokeWidth={2} aria-hidden="true" />{/if}
					<span class="truncate">{chip.text}</span>
				</div>
			{/key}
		{/if}

		<!-- HTML5 control bar -->
		{#if isHtml5}
			<div
				class={[
					'absolute inset-x-0 bottom-0 z-10 bg-gradient-to-t from-black/80 via-black/40 to-transparent transition-opacity duration-150',
					controlsVisible ? 'opacity-100' : 'pointer-events-none opacity-0'
				]}
				onpointerenter={(e) => e.pointerType === 'mouse' && (hoverControls = true)}
				onpointerleave={() => (hoverControls = false)}
				onfocusin={poke}
				role="group"
				aria-label="Player controls"
			>
				<Controls
					playing={store.playback.playing}
					{time}
					{duration}
					{buffered}
					rate={store.playback.rate}
					volume={volumePref.volume}
					{muted}
					{lockReason}
					{fullscreen}
					{pip}
					pipSupported={pipSupported && !isAudio}
					onTogglePlay={togglePlay}
					onSeek={(s) => {
						if (guard()) store.seek(s);
					}}
					onRate={(r) => {
						if (guard()) store.setRate(r);
					}}
					onVolume={setVolume}
					onToggleMute={toggleMute}
					onFullscreen={() => void toggleFullscreen()}
					onPip={() => void togglePip()}
					bind:busy={controlsBusy}
				/>
			</div>
		{/if}
	</div>

	{#if isYouTube}
		<div
			class="flex w-full shrink-0 items-center justify-center gap-3 px-3 text-xs text-white/70"
			style:height="{STRIP_H}px"
			data-testid="youtube-strip"
		>
			<span class="inline-flex items-center gap-1.5 tabular">
				<span
					class={['size-1.5 rounded-full', store.playback.playing ? 'bg-media-ok' : 'bg-white/50']}
					aria-hidden="true"
				></span>
				{stateLabel}
			</span>
			{#if lockReason}
				<span class="inline-flex items-center gap-1 text-white/60">
					<Lock size={12} strokeWidth={2} aria-hidden="true" />
					Only people with player control can play, pause or seek
				</span>
			{/if}
		</div>
	{/if}
</div>
