<script lang="ts">
	/**
	 * The room player (DESIGN §6.4, §8.1, §9.1): hosts the adapter chosen by `media.source`, runs
	 * the sync driver, draws the control bar and every overlay, and reports status / meta / ended.
	 * One instance lives for the whole room visit; layout changes never remount it.
	 *
	 * HTML5 media, and YouTube in "Sameframe controls" mode: a click or tap on the picture is never
	 * a command, it only shows or hides the controls. Commands come from the bar, the centre play
	 * button (while paused), keyboard shortcuts, touch double-tap seeking and Media Session
	 * (ARCHITECTURE §5.4). The YouTube iframe then sits under a transparent shield, inert and out
	 * of the tab order.
	 *
	 * YouTube in "YouTube controls" mode (the default): the embed shows its own controls, the
	 * arbiter (`arbiter.ts`) reads what the viewer does there, and a slim strip under the picture
	 * holds the sync status, reactions, fullscreen and the mode switch.
	 */
	import { onMount, untrack, type Snippet } from 'svelte';
	import Download from '@lucide/svelte/icons/download';
	import Lock from '@lucide/svelte/icons/lock';
	import Maximize from '@lucide/svelte/icons/maximize';
	import Minimize from '@lucide/svelte/icons/minimize';
	import Music from '@lucide/svelte/icons/music';
	import Pause from '@lucide/svelte/icons/pause';
	import Play from '@lucide/svelte/icons/play';
	import TriangleAlert from '@lucide/svelte/icons/triangle-alert';
	import VolumeX from '@lucide/svelte/icons/volume-x';
	import WifiOff from '@lucide/svelte/icons/wifi-off';
	import { library, type Media } from '#lib/api';
	import { Button, Spinner, layer } from '#lib/ui';
	import { session } from '#lib/session.svelte.ts';
	import { YOUTUBE_PLACEHOLDER_TITLE, type RoomStore } from '#lib/room/room.svelte.ts';
	import { SyncDriver, type AutoplayState } from '#lib/room/driver.ts';
	import type { SyncDecision } from '#lib/room/sync.ts';
	import type { PlayerAdapter, PlayerError } from './adapter';
	import { Html5Adapter } from './html5';
	import { YouTubeAdapter } from './youtube';
	import type { YouTubeIntent } from './arbiter';
	import { youtubeMode } from './youtube-mode.svelte';
	import Controls from './Controls.svelte';
	import YouTubeModeMenu from './YouTubeModeMenu.svelte';
	import { bindMediaSession, setMediaMetadata, setMediaPlaybackState } from './media-session';
	import { volumePref } from './volume.svelte';
	import { SubtitleController } from '#lib/subtitles/controller.svelte.ts';
	import SubtitleMenu from '#lib/subtitles/SubtitleMenu.svelte';
	import SubtitleOverlay from '#lib/subtitles/SubtitleOverlay.svelte';
	import { canManageFile } from '#lib/components/library/library.ts';

	type Props = {
		store: RoomStore;
		/** `t` shortcut. */
		onTheatre?: () => void;
		/** Drawn over the picture (also in full screen): call bubbles, reactions. */
		overlay?: Snippet<[{ fullscreen: boolean; controlsVisible: boolean }]>;
		/** Extra control-bar buttons (reactions). */
		barExtra?: Snippet;
		/** Keep the control bar up (e.g. a popup of `barExtra` is open). */
		holdControls?: boolean;
		class?: string;
	};

	let {
		store,
		onTheatre,
		overlay,
		barExtra,
		holdControls = false,
		class: klass = ''
	}: Props = $props();

	const HIDE_AFTER_MS = 2500;
	const SPINNER_AFTER_MS = 400;
	const CHIP_MS = 2000;
	/** Two clicks / taps closer than this are a double-click / double-tap. */
	const DOUBLE_MS = 300;
	/** The player strip under a YouTube embed with its own controls. */
	const STRIP_H = 40;
	const NO_CONTROL = 'Only people with control can play, pause or seek.';
	/** The no-control notice for YouTube's own controls shows at most this often. */
	const NO_CONTROL_EVERY_MS = 4000;

	let box = $state<HTMLDivElement | null>(null);
	/** The outer element (fills the window in the CSS fallback). */
	let frame = $state<HTMLDivElement | null>(null);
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
	let live = $state(false);
	let rates = $state<number[] | null>(null);
	let captions = $state<{ on: boolean } | null>(null);

	/** The Fullscreen API has the player box. */
	let nativeFs = $state(false);
	/**
	 * CSS "fill the window" fallback where the Fullscreen API can't take the player box (iPhone
	 * Safari): fixed, inset 0, safe-area aware, page scroll locked; Esc / back / the button exit.
	 */
	let pseudoFs = $state(false);
	const fullscreen = $derived(nativeFs || pseudoFs);

	// Menus, popovers, sheets and tooltips open inside the player while it covers the screen
	// (see #lib/ui/layer): the frame when it fills the window, the box in real fullscreen.
	$effect(() => {
		const host = pseudoFs ? frame : nativeFs ? fsTarget() : null;
		layer.host = host;
		return () => {
			if (layer.host === host) layer.host = null;
		};
	});
	let pip = $state(false);
	const pipSupported =
		typeof document !== 'undefined' &&
		'pictureInPictureEnabled' in document &&
		document.pictureInPictureEnabled;

	let controlsVisible = $state(true);
	let controlsBusy = $state(false);
	let hoverControls = $state(false);
	/** Keyboard focus is inside the bar (the bar must not fade away under it). */
	let keyboardInBar = $state(false);
	let hideTimer: ReturnType<typeof setTimeout> | null = null;
	let chip = $state<{ id: number; text: string; lock?: boolean } | null>(null);
	let chipTimer: ReturnType<typeof setTimeout> | null = null;

	const media = $derived(store.playback.media);
	const isYouTube = $derived(media?.source === 'youtube');
	/** YouTube with its own controls: no shield, no Sameframe bar, the strip below the picture. */
	const ytNative = $derived(isYouTube && youtubeMode.mode === 'native');
	let modeMenuOpen = $state(false);
	const isHtml5 = $derived(!!media && !isYouTube);
	const isAudio = $derived(isHtml5 && media?.kind === 'audio');
	const lockReason = $derived(store.lockReason('control'));
	const reconnecting = $derived(store.connection === 'reconnecting' && store.everJoined);
	const canDownload = $derived(session.can('download'));

	/* ---------------------------------------------------------------------------------- */
	/* Subtitles (HTML5 video only; YouTube has its own) — this viewer's own choice         */
	/* ---------------------------------------------------------------------------------- */

	const subs = new SubtitleController();
	/** Sameframe draws subtitles for this media. */
	const hasSubs = $derived(isHtml5 && !isAudio);
	let ccOpen = $state(false);
	/** The viewer may add tracks to the current film (owner, `canManageLibrary`, admin). */
	let ownsFile = $state<{ fileId: string; yes: boolean } | null>(null);
	const canEditSubs = $derived(
		media?.source === 'file' &&
			!!media.ref &&
			(session.can('manageLibrary') || (ownsFile?.fileId === media.ref && ownsFile.yes))
	);
	let barHeight = $state(0);

	// Follows the media and live `Media.subtitles` updates (a track added or removed by anyone).
	$effect(() => {
		const m = hasSubs ? media : null;
		untrack(() => subs.setMedia(m ?? null));
	});

	/** Looks up whether this viewer owns the film (only the owner may add, besides managers). */
	function checkFileRights() {
		const ref = media?.source === 'file' ? media.ref : null;
		if (!ref || session.can('manageLibrary') || ownsFile?.fileId === ref) return;
		library
			.getFile(ref)
			.then((f) => (ownsFile = { fileId: ref, yes: canManageFile(session.user, f) }))
			.catch(() => (ownsFile = { fileId: ref, yes: false }));
	}

	function toggleSubtitles() {
		if (hasSubs) {
			if (!subs.toggle()) flash('This film has no subtitles. Open a file from the CC menu.');
			else if (!subs.active) flash('Subtitles off');
			poke();
			return;
		}
		if (captions) {
			setCaptions(!captions.on);
			poke();
		}
	}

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
		live = false;
		rates = null;
		captions = null;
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
		const ytMode = youtubeMode.mode;
		if (
			!adapter ||
			adapter.kind !== want ||
			(adapter instanceof YouTubeAdapter && adapter.mode !== ytMode)
		) {
			if (adapter?.kind === 'youtube') adapter.destroy();
			else html5?.unload();
			if (want === 'youtube')
				attach(
					new YouTubeAdapter(ytHost!, {
						mode: ytMode,
						roomPlaying: () => store.playback.playing,
						onIntent
					})
				);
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

	// Switching the YouTube player re-creates this viewer's embed only; the sync engine brings
	// the new one to the room position.
	$effect(() => {
		const m = youtubeMode.mode;
		if (!mounted) return;
		untrack(() => {
			if (adapter instanceof YouTubeAdapter && adapter.mode !== m)
				void switchTo(store.playback.media);
		});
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
		const onFs = () => {
			const el = fsTarget();
			nativeFs = !!el && document.fullscreenElement === el;
		};
		const onPop = () => {
			if (pseudoFs) exitPseudoFs(true);
		};
		window.addEventListener('popstate', onPop);
		document.addEventListener('fullscreenchange', onFs);
		// Focus moving into the shielded YouTube iframe blurs the window: take it back, so shortcuts
		// keep working and the embed never acts on keys (it is inert and unfocusable anyway). With
		// YouTube's own controls the frame keeps focus: YouTube handles keys there.
		const onWinBlur = () =>
			setTimeout(() => {
				if (
					!ytNative &&
					document.activeElement instanceof HTMLIFrameElement &&
					ytHost?.contains(document.activeElement)
				)
					box?.focus({ preventScroll: true });
			}, 0);
		window.addEventListener('blur', onWinBlur);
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
			window.removeEventListener('popstate', onPop);
			if (pseudoFs) exitPseudoFs(true);
			window.removeEventListener('blur', onWinBlur);
			v.removeEventListener('enterpictureinpicture', onPipIn);
			v.removeEventListener('leavepictureinpicture', onPipOut);
			detach();
			if (adapter?.kind === 'youtube') adapter.destroy();
			html5?.destroy();
			if (hideTimer) clearTimeout(hideTimer);
			if (chipTimer) clearTimeout(chipTimer);
			if (clickTimer) clearTimeout(clickTimer);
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
		buffered = a.buffered();
		live = a.live();
		const r = a.rates();
		if (r?.join() !== rates?.join()) rates = r;
		const c = a.captions?.() ?? null;
		if (c?.on !== captions?.on) captions = c;
		if (media.source === 'youtube' && media.title === YOUTUBE_PLACEHOLDER_TITLE) {
			const t = a.title?.();
			if (t) store.reportTitle(media.id, t);
		}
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

	let noControlAt = -Infinity;

	/**
	 * What the viewer did in YouTube's own controls (the arbiter read it). With `control` it is a
	 * normal room command, applied optimistically so the engine's target already agrees with the
	 * player. Without, the player is put back to the room state and a quiet notice explains why.
	 */
	function onIntent(i: YouTubeIntent): boolean {
		if (!store.playback.media || autoplay === 'blocked') {
			driver?.recheck();
			return false;
		}
		if (!store.can('control')) {
			const now = Date.now();
			if (now - noControlAt >= NO_CONTROL_EVERY_MS) {
				noControlAt = now;
				flash(NO_CONTROL, true);
			}
			driver?.recheck();
			return false;
		}
		switch (i.type) {
			case 'play':
				store.play(i.position);
				break;
			case 'pause':
				store.pause(i.position);
				break;
			case 'seek':
				store.seek(i.position);
				break;
			case 'rate':
				store.setRate(i.rate);
				break;
		}
		// An intent the server deduplicates or refuses is reverted: converge on the room state.
		driver?.recheck();
		return true;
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
		// Pause where this viewer sees the picture; resume from the room's (paused) position,
		// which every player is held at — a player's own clock may lag behind a fresh seek.
		if (store.playback.playing) store.pause(currentPosition());
		else store.play();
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

	/** What goes full screen: the picture, or with YouTube's controls the picture and its strip. */
	function fsTarget(): HTMLElement | null {
		return ytNative ? frame : box;
	}

	async function toggleFullscreen() {
		const el = fsTarget();
		if (!el) return;
		if (pseudoFs) return exitPseudoFs();
		if (document.fullscreenElement) {
			await document.exitFullscreen().catch(() => {});
			return;
		}
		if (document.fullscreenEnabled && typeof el.requestFullscreen === 'function') {
			try {
				await el.requestFullscreen({ navigationUI: 'hide' });
				return;
			} catch {
				/* refused: fill the window instead */
			}
		}
		enterPseudoFs();
	}

	let savedOverflow = '';
	function enterPseudoFs() {
		pseudoFs = true;
		savedOverflow = document.documentElement.style.overflow;
		document.documentElement.style.overflow = 'hidden';
		// The phone's back gesture leaves the mode instead of the room.
		try {
			history.pushState({ ...(history.state as object | null), sameframeFill: true }, '');
		} catch {
			/* history unavailable */
		}
		poke();
	}

	function exitPseudoFs(fromHistory = false) {
		if (!pseudoFs) return;
		pseudoFs = false;
		document.documentElement.style.overflow = savedOverflow;
		if (!fromHistory && (history.state as { sameframeFill?: boolean } | null)?.sameframeFill)
			history.back();
	}

	function setCaptions(on: boolean) {
		adapter?.setCaptions?.(on);
		captions = adapter?.captions?.() ?? null;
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
		!store.playback.playing ||
			controlsBusy ||
			holdControls ||
			ccOpen ||
			modeMenuOpen ||
			hoverControls ||
			keyboardInBar ||
			isAudio ||
			!!error ||
			autoplay === 'blocked'
	);

	function poke() {
		controlsVisible = true;
		if (hideTimer) clearTimeout(hideTimer);
		hideTimer = setTimeout(() => {
			if (!keepVisible) controlsVisible = false;
		}, HIDE_AFTER_MS);
	}

	function hideControls() {
		if (hideTimer) clearTimeout(hideTimer);
		controlsVisible = false;
	}

	$effect(() => {
		if (keepVisible) controlsVisible = true;
		else untrack(poke);
	});

	/**
	 * Single click / tap on the picture: show the controls, or hide them if they were showing
	 * and playback is running. Never a command.
	 */
	function toggleControls() {
		if (controlsVisible && !keepVisible) hideControls();
		else poke();
	}

	let clickTimer: ReturnType<typeof setTimeout> | null = null;
	let lastTap = { at: 0, x: 0 };
	/** Where a click hid the bar: the small jitter of the same mouse must not bring it back. */
	let hiddenAt: { x: number; y: number } | null = null;

	function onBoxPointerMove(e: PointerEvent) {
		if (e.pointerType !== 'mouse') return;
		if (hiddenAt && Math.hypot(e.clientX - hiddenAt.x, e.clientY - hiddenAt.y) < 16) return;
		hiddenAt = null;
		poke();
	}

	/** Pointer type of the last press (click events are not PointerEvents everywhere). */
	let lastPointer = 'mouse';
	const pointerOf = (e: MouseEvent) => (e as PointerEvent).pointerType || lastPointer;

	/** Mouse / pen on the shield. Touch is handled in onShieldPointerUp. */
	function onShieldClick(e: MouseEvent) {
		if (pointerOf(e) === 'touch') return;
		// The second click of a double-click: the dblclick handler takes over.
		if (e.detail > 1) {
			if (clickTimer) clearTimeout(clickTimer);
			clickTimer = null;
			return;
		}
		const at = { x: e.clientX, y: e.clientY };
		if (clickTimer) clearTimeout(clickTimer);
		clickTimer = setTimeout(() => {
			clickTimer = null;
			toggleControls();
			hiddenAt = controlsVisible ? null : at;
		}, DOUBLE_MS);
	}

	function onShieldDblClick(e: MouseEvent) {
		if (pointerOf(e) === 'touch') return;
		if (clickTimer) clearTimeout(clickTimer);
		clickTimer = null;
		void toggleFullscreen();
	}

	function onShieldPointerUp(e: PointerEvent) {
		if (e.pointerType !== 'touch') return;
		const now = Date.now();
		const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
		const x = (e.clientX - rect.left) / rect.width;
		if (now - lastTap.at < DOUBLE_MS && Math.abs(x - lastTap.x) < 0.2) {
			if (clickTimer) clearTimeout(clickTimer);
			clickTimer = null;
			lastTap = { at: 0, x: 0 };
			if (x < 1 / 3) seekBy(-10);
			else if (x > 2 / 3) seekBy(10);
			else void toggleFullscreen();
			return;
		}
		lastTap = { at: now, x };
		if (clickTimer) clearTimeout(clickTimer);
		clickTimer = setTimeout(() => {
			clickTimer = null;
			toggleControls();
		}, DOUBLE_MS);
	}

	function onBarFocusIn(e: FocusEvent) {
		const t = e.target as HTMLElement | null;
		keyboardInBar = !!t?.matches?.(':focus-visible');
		poke();
	}

	function onBarFocusOut(e: FocusEvent) {
		const next = e.relatedTarget as Node | null;
		if (!next || !(e.currentTarget as HTMLElement).contains(next)) keyboardInBar = false;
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
		// Esc closes an open menu / popover first (it lives inside the player now).
		if (
			e.key === 'Escape' &&
			pseudoFs &&
			!e.defaultPrevented &&
			!document.querySelector('[role="dialog"], [role="menu"]')
		) {
			e.preventDefault();
			exitPseudoFs();
			return;
		}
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
			case 'c':
				if (!media) return;
				e.preventDefault();
				toggleSubtitles();
				break;
			case 't':
				if (onTheatre) {
					e.preventDefault();
					onTheatre();
				}
				break;
		}
	}

	/** The large centre button (or the "Paused" label without `control`). */
	const showCentre = $derived(
		!!media &&
			!ytNative &&
			!store.playback.playing &&
			!error &&
			autoplay !== 'blocked' &&
			!showSpinner
	);

	/** The strip's sync status. */
	const syncStatus = $derived.by((): { label: string; tone: 'ok' | 'busy' | 'idle' } => {
		const st = store.sync.state;
		if (error) return { label: 'Can’t play', tone: 'idle' };
		if (autoplay === 'blocked') return { label: 'Not joined', tone: 'idle' };
		if (st === 'buffering') return { label: 'Buffering…', tone: 'busy' };
		if (st === 'correcting') return { label: 'Syncing…', tone: 'busy' };
		if (st === 'holding') return { label: 'Starting…', tone: 'busy' };
		if (st === 'ended') return { label: 'Ended', tone: 'idle' };
		if (st === 'idle') return { label: 'Loading…', tone: 'busy' };
		return store.playback.playing
			? { label: 'In sync', tone: 'ok' }
			: { label: 'Paused · in sync', tone: 'idle' };
	});
	const idleText = $derived(
		store.demo
			? 'The demo film isn’t playing right now.'
			: store.can('queue')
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
	bind:this={frame}
	class={[
		'[container-type:size] flex flex-col bg-player',
		pseudoFs
			? 'fixed inset-0 z-[60] pt-[env(safe-area-inset-top)] pr-[env(safe-area-inset-right)] pb-[env(safe-area-inset-bottom)] pl-[env(safe-area-inset-left)]'
			: 'relative size-full',
		klass
	]}
	data-testid="player"
	data-fill={pseudoFs || undefined}
>
	<!-- The picture area; with YouTube's controls the strip sits below it, at the bottom edge. -->
	<div class="[container-type:size] flex min-h-0 w-full flex-1 items-center justify-center">
		<div
			bind:this={box}
			class={[
				'relative overflow-hidden bg-player outline-none select-none',
				// In real fullscreen the box is the containing block of what is portaled into it
				// (as the browser and the menu positioning both see it).
				nativeFs && !ytNative && '[contain:layout]',
				!controlsVisible && !ytNative && 'cursor-none'
			]}
			style:width="min(100cqw, calc(100cqh * 16 / 9))"
			style:aspect-ratio="16 / 9"
			tabindex="-1"
			onpointermove={onBoxPointerMove}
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
				tabindex="-1"
			></video>

			<!--
			YouTube iframe host. Sameframe controls: no controls of its own, inert, and under the shield
			below. YouTube controls: a normal, focusable frame.
		-->
			<div
				bind:this={ytHost}
				class={[
					'absolute inset-0 [&>iframe]:size-full',
					!ytNative && 'pointer-events-none',
					!isYouTube && 'hidden'
				]}
				data-testid="youtube"
				data-mode={isYouTube ? youtubeMode.mode : undefined}
				inert={!ytNative}
			></div>

			{#if !media}
				<div
					class="absolute inset-0 flex flex-col items-center justify-center gap-1 p-6 text-center"
				>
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

			{#if hasSubs}
				<SubtitleOverlay
					{video}
					index={subs.index}
					offset={subs.offset}
					style={subs.style}
					lift={controlsVisible && !error ? barHeight + 4 : null}
				/>
			{/if}

			<!--
			Shield: covers the whole picture for every source, so no click ever reaches the media
			(or the YouTube iframe). A click only shows / hides the controls.
		-->
			{#if media && !ytNative}
				<div
					class="absolute inset-0"
					role="presentation"
					data-testid="player-shield"
					onpointerdown={(e) => (lastPointer = e.pointerType)}
					onpointerup={onShieldPointerUp}
					onclick={onShieldClick}
					ondblclick={onShieldDblClick}
					oncontextmenu={(e) => isYouTube && e.preventDefault()}
				></div>
			{/if}

			<!-- Paused: the large centre play button, the only clickable target on the picture. -->
			{#if showCentre}
				{#if lockReason}
					<div
						class="pointer-events-none absolute inset-0 flex items-center justify-center"
						data-testid="paused-label"
					>
						<span
							class="inline-flex items-center gap-1.5 rounded-full bg-black/60 px-3 py-1.5 text-sm font-medium text-white/85"
						>
							<Pause size={14} strokeWidth={2.25} aria-hidden="true" />
							Paused
						</span>
					</div>
				{:else}
					<button
						type="button"
						class="absolute top-1/2 left-1/2 flex size-[clamp(56px,16cqh,84px)] -translate-x-1/2 -translate-y-1/2 items-center justify-center rounded-full bg-black/55 text-white shadow-float ring-1 ring-white/25 backdrop-blur-sm transition-[transform,background-color] duration-150 hover:scale-105 hover:bg-accent hover:text-accent-ink focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-white"
						aria-label="Play"
						data-testid="centre-play"
						onclick={togglePlay}
					>
						<Play
							class="ml-[8%] size-[42%]"
							fill="currentColor"
							strokeWidth={0}
							aria-hidden="true"
						/>
					</button>
				{/if}
			{/if}

			<!-- Reconnecting banner -->
			{#if reconnecting}
				<div
					class="absolute inset-x-0 top-0 z-10 flex items-center justify-center gap-2 bg-danger/85 px-3 py-1 text-xs font-medium text-white"
					role="status"
				>
					<WifiOff size={14} strokeWidth={2} aria-hidden="true" />
					Reconnecting… playback continues
					<button
						type="button"
						class="underline underline-offset-2"
						onclick={() => store.retryNow()}
					>
						Retry now
					</button>
				</div>
			{/if}

			<!-- Autoplay fallbacks (on top of everything else) -->
			{#if media && autoplay === 'muted'}
				<button
					type="button"
					class={[
						'absolute left-3 z-20 inline-flex h-10 items-center gap-2 rounded-full bg-accent px-4 text-base font-semibold text-accent-ink shadow-float',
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
						{#if errorHint}<p class="max-w-sm text-sm text-balance text-white/70">
								{errorHint}
							</p>{/if}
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
							'pointer-events-none absolute left-3 z-10 inline-flex animate-fade-in items-center gap-1.5 bg-black/75 px-3 py-1.5 text-sm font-medium text-white transition-[bottom] duration-150',
							ytNative ? 'max-w-[calc(100%-1.5rem)] rounded-card' : 'max-w-[80%] rounded-full',
							// YouTube's own controls fill the bottom (and its title the top): sit under the title.
							ytNative
								? autoplay === 'muted'
									? 'top-20'
									: 'top-16'
								: media && controlsVisible
									? live
										? 'bottom-16'
										: 'bottom-24'
									: 'bottom-3'
						]}
						data-testid="player-chip"
						role="status"
					>
						{#if chip.lock}<Lock size={13} strokeWidth={2} aria-hidden="true" />{/if}
						<span class={ytNative ? 'line-clamp-2' : 'truncate'}>{chip.text}</span>
					</div>
				{/key}
			{/if}

			{@render overlay?.({ fullscreen, controlsVisible: controlsVisible && !!media })}

			<!-- The control bar (every source but YouTube with its own controls) -->
			{#if media && !ytNative}
				<div
					class={[
						'absolute inset-x-0 bottom-0 z-10 bg-gradient-to-t from-black/80 via-black/40 to-transparent transition-opacity duration-150',
						controlsVisible ? 'opacity-100' : 'pointer-events-none opacity-0'
					]}
					onpointerenter={(e) => e.pointerType === 'mouse' && (hoverControls = true)}
					onpointerleave={() => (hoverControls = false)}
					onfocusin={onBarFocusIn}
					onfocusout={onBarFocusOut}
					role="group"
					aria-label="Player controls"
					data-testid="player-controls"
					data-visible={controlsVisible}
					bind:clientHeight={barHeight}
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
						pipSupported={pipSupported && isHtml5 && !isAudio}
						{live}
						{rates}
						{captions}
						onCaptions={setCaptions}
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
						extra={controlsExtra}
						cc={hasSubs ? ccButton : undefined}
					/>
				</div>
			{/if}
		</div>
	</div>

	<!-- YouTube with its own controls: the player strip (DESIGN §9.1). -->
	{#if ytNative}
		<div
			class="flex w-full shrink-0 items-center gap-1 pr-1 pl-3 text-sm text-white/70"
			style:height="{STRIP_H}px"
			data-testid="youtube-strip"
		>
			<span
				class="inline-flex min-w-0 items-center gap-2"
				role="status"
				data-testid="sync-status"
				data-state={store.sync.state}
			>
				<span
					class={[
						'size-2 shrink-0 rounded-full',
						syncStatus.tone === 'ok'
							? 'bg-media-ok'
							: syncStatus.tone === 'busy'
								? 'bg-warn'
								: 'bg-white/40'
					]}
					aria-hidden="true"
				></span>
				<span class="truncate">{syncStatus.label}</span>
			</span>
			{#if lockReason}
				<span
					class="ml-2 inline-flex shrink-0 items-center gap-1 text-white/50"
					title={NO_CONTROL}
					data-testid="view-only"
				>
					<Lock size={12} strokeWidth={2.25} aria-hidden="true" />
					<span class="max-sm:hidden">View only</span>
				</span>
			{/if}
			<span class="flex-1"></span>
			{@render barExtra?.()}
			<Button
				variant="media"
				size="sm"
				icon={fullscreen ? Minimize : Maximize}
				aria-label={fullscreen ? 'Exit full screen' : 'Full screen'}
				tooltip={fullscreen ? 'Exit full screen' : 'Full screen (keeps calls and reactions)'}
				aria-keyshortcuts="f"
				onclick={() => void toggleFullscreen()}
			/>
			<YouTubeModeMenu bind:open={modeMenuOpen} />
		</div>
	{/if}
</div>

{#snippet ccButton()}
	<SubtitleMenu {subs} canEdit={canEditSubs} bind:open={ccOpen} onOpen={checkFileRights} />
{/snippet}

{#snippet controlsExtra()}
	{@render barExtra?.()}
	{#if isYouTube}<YouTubeModeMenu inBar bind:open={modeMenuOpen} />{/if}
{/snippet}
