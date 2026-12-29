<script lang="ts">
	import { site } from '#lib/site.svelte.ts';
	/**
	 * The room (DESIGN §6): one RoomStore + one Player for the whole visit. Layout changes
	 * (desktop / tablet / phone / landscape phone, theatre) are CSS-only so the player is never
	 * remounted.
	 */
	import { onMount, untrack } from 'svelte';
	import { MediaQuery } from 'svelte/reactivity';
	import { page } from '$app/state';
	import MessageSquare from '@lucide/svelte/icons/message-square';
	import Plus from '@lucide/svelte/icons/plus';
	import Settings from '@lucide/svelte/icons/settings';
	import X from '@lucide/svelte/icons/x';
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';
	import { rooms as roomsApi, type LibraryFile, type QueueAddMode } from '#lib/api';
	import { Button, Modal, Skeleton, Spinner, TabPanel, Tabs, toast, type TabItem } from '#lib/ui';
	import { account } from '#lib/account.svelte.ts';
	import { seatText } from '#lib/room/entry.ts';
	import { session } from '#lib/session.svelte.ts';
	import { RoomStore } from '#lib/room/room.svelte.ts';
	import Player from '#lib/player/Player.svelte';
	import { youtubeMode } from '#lib/player/youtube-mode.svelte.ts';
	import AddMedia from './AddMedia.svelte';
	import ChatComposer from './ChatComposer.svelte';
	import ChatPanel from './ChatPanel.svelte';
	import LibraryPicker from './LibraryPicker.svelte';
	import MemberConfirm from './MemberConfirm.svelte';
	import { SOURCE_LABEL } from './MediaThumb.svelte';
	import PeoplePanel from './PeoplePanel.svelte';
	import QueuePanel from './QueuePanel.svelte';
	import ReactionLayer from './ReactionLayer.svelte';
	import ReactionPicker from './ReactionPicker.svelte';
	import RoomGone from './RoomGone.svelte';
	import RoomTopBar from './RoomTopBar.svelte';
	import SettingsPanel from './SettingsPanel.svelte';
	import CallBubbles from './call/CallBubbles.svelte';
	import PeopleStrip from './call/PeopleStrip.svelte';

	type Props = { id: string; onRejoin: () => void };
	let { id, onRejoin }: Props = $props();

	type Tab = 'chat' | 'queue' | 'people' | 'settings';

	// RoomView is keyed by id in the page, so the id is fixed for this instance.
	const roomId = untrack(() => id);
	const store = new RoomStore(roomId, {
		url: roomsApi.roomSocketUrl(roomId),
		notice: (message, tone) => (tone === 'error' ? toast.error(message) : toast.info(message))
	});

	onMount(() => {
		// Development aid (and the e2e tests, which opt in with `window.__sameframeE2E` so they
		// can also run against a production build): inspect the room from the console.
		if (import.meta.env.DEV || (window as unknown as { __sameframeE2E?: boolean }).__sameframeE2E)
			(window as unknown as { __sameframeRoom?: RoomStore }).__sameframeRoom = store;
		void store.enter();
		if (site.production && session.user && !session.user.guest)
			void account.ensure(session.user.id);
		return () => store.destroy();
	});

	/** Fixed for the visit: after "Leave" the session is gone, but the page is still a guest's. */
	const guest = untrack(() => !!session.user?.guest);
	const userId = untrack(() => session.user?.id);

	/** The back arrow keeps the guest session ("Join again" works); "Leave" ends it. */
	function guestLeave(forGood: boolean) {
		store.leaveRoom(forGood ? 'left_for_good' : 'left');
		if (forGood) void session.endGuest();
	}

	/* ---- layout ---------------------------------------------------------------------- */

	const desktop = new MediaQuery('min-width: 1024px', false);
	const md = new MediaQuery('min-width: 768px', false);
	const landscape = new MediaQuery(
		'(orientation: landscape) and (max-height: 500px) and (max-width: 1023.98px)',
		false
	);
	const layout = $derived(
		landscape.current ? 'landscape' : desktop.current ? 'desktop' : md.current ? 'tablet' : 'phone'
	);

	const THEATRE_KEY = 'sameframe.theatre';
	let theatre = $state(readTheatre());
	function readTheatre() {
		try {
			return localStorage.getItem(THEATRE_KEY) === '1';
		} catch {
			return false;
		}
	}
	function toggleTheatre() {
		if (layout === 'landscape') {
			overlayOpen = !overlayOpen;
			return;
		}
		if (layout !== 'desktop') return;
		theatre = !theatre;
		try {
			localStorage.setItem(THEATRE_KEY, theatre ? '1' : '0');
		} catch {
			/* storage unavailable */
		}
	}

	let overlayOpen = $state(false);
	/** The control bar's reaction row is open: keep the bar up. */
	let barPickerOpen = $state(false);

	/* ---- tabs ------------------------------------------------------------------------ */

	let tab = $state<Tab>(page.url.searchParams.get('panel') === 'settings' ? 'settings' : 'chat');
	let unread = $state(0);
	let seenChat = 0;
	$effect(() => {
		const n = store.chat.length;
		if (
			tab === 'chat' &&
			(layout !== 'landscape' || overlayOpen) &&
			!(layout === 'desktop' && theatre)
		) {
			unread = 0;
			seenChat = n;
			return;
		}
		const fresh = store.chat
			.slice(seenChat)
			.filter((m) => m.kind === 'user' && m.user?.id !== store.self?.userId);
		unread = fresh.length;
	});

	const tabs = $derived<TabItem<Tab>[]>([
		{ value: 'chat', label: 'Chat', count: unread || null },
		{ value: 'queue', label: 'Queue', count: store.queue.length || null },
		{ value: 'people', label: 'People', count: seatText(store.members.length, store.capacity) }
	]);

	function showPeople() {
		if (layout === 'desktop' && theatre) toggleTheatre();
		tab = 'people';
	}
	function showSettings() {
		if (layout === 'desktop' && theatre) toggleTheatre();
		tab = 'settings';
	}

	/* ---- add media ------------------------------------------------------------------- */

	let draft = $state('');
	let sheetOpen = $state(false);
	let pickerOpen = $state(false);

	function openLibrary() {
		sheetOpen = false;
		pickerOpen = true;
	}

	function pickFile(f: LibraryFile, mode: QueueAddMode) {
		if (store.addFile(f.id, mode) && mode === 'last' && store.playback.media)
			toast.success('Added to queue');
	}

	/* ---- document / viewport --------------------------------------------------------- */

	$effect(() => {
		document.title = site.title(store.room ? store.room.name : 'Room');
	});

	// Toasts ride above the phone composer.
	$effect(() => {
		const root = document.documentElement;
		if (layout === 'phone') root.style.setProperty('--toast-offset', '76px');
		else root.style.removeProperty('--toast-offset');
		return () => root.style.removeProperty('--toast-offset');
	});

	/** Tracks the visual viewport so the on-screen keyboard never covers the message field. */
	function viewport(node: HTMLElement) {
		const vv = window.visualViewport;
		if (!vv) return;
		const update = () => {
			node.style.setProperty('--vv-h', `${Math.round(vv.height)}px`);
			node.style.setProperty('--vv-top', `${Math.round(vv.offsetTop)}px`);
		};
		update();
		vv.addEventListener('resize', update);
		vv.addEventListener('scroll', update);
		return {
			destroy() {
				vv.removeEventListener('resize', update);
				vv.removeEventListener('scroll', update);
			}
		};
	}

	const media = $derived(store.playback.media);
	const isYouTube = $derived(media?.source === 'youtube');
</script>

{#if store.phase === 'gone' && store.gone}
	<RoomGone
		reason={store.gone}
		{onRejoin}
		{guest}
		owner={!!store.info && store.info.ownerId === userId}
		capacity={store.capacity}
	/>
{:else if store.phase === 'loading'}
	<div class="fixed inset-0 flex flex-col bg-bg" aria-busy="true" data-testid="room-loading">
		<div class="flex h-12 items-center gap-3 border-b border-line bg-surface px-3">
			{#if guest}
				<Button
					variant="ghost"
					size="sm"
					icon={ArrowLeft}
					aria-label="Leave the room"
					onclick={() => guestLeave(false)}
				/>
			{:else}
				<Button href="/" variant="ghost" size="sm" icon={ArrowLeft} aria-label="Back to rooms" />
			{/if}
			<Skeleton class="h-5 w-40" />
		</div>
		<div class="flex flex-1 flex-col lg:flex-row">
			<div
				class="flex aspect-video items-center justify-center bg-player text-white/70 lg:aspect-auto lg:flex-1"
			>
				<span class="inline-flex items-center gap-2 text-sm">
					<Spinner size={16} />
					{store.connection === 'reconnecting'
						? 'Can’t reach the room. Retrying…'
						: 'Joining the room…'}
				</span>
			</div>
			<div class="flex flex-col gap-3 p-4 lg:w-[360px] lg:border-l lg:border-line">
				{#each [0, 1, 2, 3] as i (i)}
					<div class="flex items-center gap-3">
						<Skeleton class="size-8" rounded="full" /><Skeleton class="h-4 flex-1" />
					</div>
				{/each}
			</div>
		</div>
	</div>
{:else}
	<div
		use:viewport
		class={[
			'room bg-bg text-text',
			layout,
			theatre && 'theatre',
			isYouTube && 'yt',
			isYouTube && youtubeMode.mode === 'native' && 'yt-native',
			overlayOpen && 'overlay-open'
		]}
		data-layout={layout}
		data-testid="room"
	>
		<div class="a-top min-w-0">
			<RoomTopBar
				{store}
				{theatre}
				onTheatre={toggleTheatre}
				onPeople={showPeople}
				onSettings={showSettings}
				onGuestLeave={guestLeave}
			/>
		</div>

		<section class="a-player relative min-h-0 min-w-0 bg-player" aria-label="Player">
			<Player {store} onTheatre={toggleTheatre} holdControls={barPickerOpen}>
				{#snippet overlay({ fullscreen, controlsVisible })}
					<ReactionLayer {store} />
					{#if fullscreen || layout === 'landscape' || (layout === 'desktop' && theatre)}
						<CallBubbles {store} {controlsVisible} />
					{/if}
				{/snippet}
				{#snippet barExtra()}
					<ReactionPicker {store} onMedia onOpenChange={(o) => (barPickerOpen = o)} />
				{/snippet}
			</Player>
			{#if layout === 'landscape'}
				<!-- Both on the left so the chat overlay (right third) never covers them. -->
				<div class="pointer-events-none absolute top-0 left-0 z-40 flex gap-1 p-2">
					<Button
						href={guest ? undefined : '/'}
						onclick={guest ? () => guestLeave(false) : undefined}
						variant="media"
						size="sm"
						icon={ArrowLeft}
						aria-label={guest ? 'Leave the room' : 'Back to rooms'}
						class="pointer-events-auto bg-black/40"
					/>
					<Button
						variant="media"
						size="sm"
						icon={overlayOpen ? X : MessageSquare}
						aria-label={overlayOpen ? 'Hide chat' : 'Show chat'}
						aria-pressed={overlayOpen}
						class="pointer-events-auto bg-black/40"
						onclick={() => {
							overlayOpen = !overlayOpen;
							tab = 'chat';
						}}
					/>
				</div>
			{/if}
		</section>

		<div class="a-info min-w-0 border-t border-line bg-surface px-3 py-2.5 lg:px-4">
			<p
				class={['flex min-w-0 items-center gap-1.5 text-sm text-muted', !store.demo && 'mb-2']}
				data-testid="now-playing-line"
			>
				{#if media}
					<span class="shrink-0">Now playing:</span>
					<span class="truncate font-medium text-text" title={media.title}>{media.title}</span>
					<span class="shrink-0">
						· {SOURCE_LABEL[media.source]} · added by {media.addedBy.name}
					</span>
				{:else}
					<span>Nothing playing.</span>
				{/if}
			</p>
			{#if !store.demo}<AddMedia {store} variant="bar" onLibrary={openLibrary} />{/if}
		</div>

		<aside
			class="a-side [container-type:size] flex min-h-0 min-w-0 flex-col bg-surface"
			aria-label="Room sidebar"
		>
			{#if layout === 'phone'}
				<PeopleStrip {store} variant="phone" />
			{:else if layout !== 'landscape'}
				<PeopleStrip {store} variant="side" />
			{/if}
			<Tabs
				bind:value={tab}
				items={tabs}
				label="Room panels"
				fill={layout !== 'desktop'}
				class="min-h-0 flex-1"
				listClass={layout === 'desktop' ? 'h-12 px-2' : 'px-1'}
			>
				{#snippet aside()}
					{#if layout !== 'phone' && layout !== 'landscape'}
						<Button
							variant={tab === 'settings' ? 'secondary' : 'ghost'}
							size="sm"
							icon={Settings}
							aria-label="Room settings"
							tooltip="Room settings"
							aria-pressed={tab === 'settings'}
							onclick={() => (tab = 'settings')}
							class="mr-1"
						/>
					{/if}
				{/snippet}
				<TabPanel value="chat" class="flex min-h-0 flex-1 flex-col">
					<ChatPanel
						{store}
						bind:draft
						composer={layout !== 'phone'}
						active={tab === 'chat'}
						class="min-h-0 flex-1"
					/>
				</TabPanel>
				<TabPanel value="queue" class="flex min-h-0 flex-1 flex-col">
					<QueuePanel {store} onLibrary={openLibrary} class="min-h-0 flex-1" />
				</TabPanel>
				<TabPanel value="people" class="flex min-h-0 flex-1 flex-col">
					<PeoplePanel {store} class="min-h-0 flex-1" />
				</TabPanel>
				<TabPanel value="settings" class="flex min-h-0 flex-1 flex-col">
					{#if layout === 'phone'}
						<div class="flex items-center justify-between border-b border-line px-4 py-2">
							<h2 class="font-semibold">Room settings</h2>
							<Button variant="ghost" size="sm" onclick={() => (tab = 'chat')}>Done</Button>
						</div>
					{/if}
					<SettingsPanel {store} class="min-h-0 flex-1" />
				</TabPanel>
			</Tabs>
		</aside>

		<div
			class="a-composer border-t border-line bg-surface px-2 pt-2 pb-[max(8px,env(safe-area-inset-bottom))]"
		>
			<div class="flex items-end gap-2">
				{#if !store.demo}
					<Button
						icon={Plus}
						aria-label="Add media"
						disabledReason={store.lockReason('queue')}
						onclick={() => (sheetOpen = true)}
					/>
				{/if}
				<ChatComposer {store} bind:value={draft} class="flex-1" />
			</div>
		</div>
	</div>

	<Modal
		bind:open={sheetOpen}
		title="Add media"
		description={guest
			? 'Paste a link to a video.'
			: 'Paste a link, or pick something from the library.'}
	>
		<div class="flex flex-col gap-3">
			<AddMedia
				{store}
				variant="stacked"
				onLibrary={openLibrary}
				onAdded={() => (sheetOpen = false)}
			/>
			{#if !guest}<Button block onclick={openLibrary}>Pick from library</Button>{/if}
		</div>
	</Modal>
	{#if !guest}<LibraryPicker
			bind:open={pickerOpen}
			busyRoom={!!store.playback.media}
			onPick={pickFile}
		/>{/if}
	<MemberConfirm {store} />
{/if}

<style>
	.room {
		position: fixed;
		inset-inline: 0;
		top: var(--vv-top, 0px);
		height: var(--vv-h, 100dvh);
		display: grid;
		overflow: hidden;
		/* phone (portrait) */
		grid-template-columns: minmax(0, 1fr);
		grid-template-rows: auto auto minmax(0, 1fr) auto;
		grid-template-areas: 'top' 'player' 'side' 'composer';
	}
	.a-top {
		grid-area: top;
	}
	.a-player {
		grid-area: player;
		aspect-ratio: 16 / 9;
	}
	.room.yt:not(.desktop):not(.landscape) .a-player {
		aspect-ratio: auto;
		height: calc(100vw * 9 / 16 + 32px);
	}
	/* YouTube's own controls: the picture plus the 40 px player strip under it. */
	.room.yt-native:not(.desktop):not(.landscape) .a-player {
		height: calc(100vw * 9 / 16 + 40px);
	}
	.a-info {
		grid-area: info;
		display: none;
	}
	.a-side {
		grid-area: side;
	}
	.a-composer {
		grid-area: composer;
	}

	/* tablet */
	.room.tablet {
		grid-template-rows: auto auto auto minmax(0, 1fr);
		grid-template-areas: 'top' 'player' 'info' 'side';
	}
	.room.tablet .a-info,
	.room.desktop .a-info {
		display: block;
	}
	.room.tablet .a-composer,
	.room.desktop .a-composer,
	.room.landscape .a-composer {
		display: none;
	}
	.room.tablet .a-side {
		border-top: 1px solid var(--line);
	}

	/* desktop */
	.room.desktop {
		grid-template-columns: minmax(0, 1fr) 360px;
		grid-template-rows: auto minmax(0, 1fr) auto;
		grid-template-areas: 'top side' 'player side' 'info side';
	}
	.room.desktop .a-player {
		aspect-ratio: auto;
	}
	.room.desktop .a-side {
		border-left: 1px solid var(--line);
	}
	.room.desktop.theatre {
		grid-template-columns: minmax(0, 1fr) 0;
	}
	.room.desktop.theatre .a-side {
		display: none;
	}

	/* landscape phone: the player fills the screen; chat is a translucent overlay */
	.room.landscape {
		grid-template-columns: minmax(0, 1fr);
		grid-template-rows: minmax(0, 1fr);
		grid-template-areas: 'player';
	}
	.room.landscape .a-top,
	.room.landscape .a-info {
		display: none;
	}
	.room.landscape .a-player {
		aspect-ratio: auto;
	}
	.room.landscape .a-side {
		display: none;
		grid-area: player;
		justify-self: end;
		width: 36%;
		min-width: 260px;
		z-index: 30;
		background: color-mix(in srgb, var(--surface) 82%, transparent);
		backdrop-filter: blur(8px);
		border-left: 1px solid var(--line);
	}
	.room.landscape.overlay-open .a-side {
		display: flex;
	}
</style>
