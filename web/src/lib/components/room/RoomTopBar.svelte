<script lang="ts">
	import { site } from '#lib/site.svelte.ts';
	/**
	 * Room top bar (DESIGN §6.1 / §6.3). Desktop & tablet: back · name · Invite · sync pill ·
	 * theatre · account (the avatar stack only in theatre mode — otherwise the people strip
	 * already shows everyone). Phone: back · name · sync dot · people count · ⋯.
	 */
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';
	import Link2 from '@lucide/svelte/icons/link-2';
	import LogOut from '@lucide/svelte/icons/log-out';
	import Monitor from '@lucide/svelte/icons/monitor';
	import Moon from '@lucide/svelte/icons/moon';
	import PanelRightClose from '@lucide/svelte/icons/panel-right-close';
	import PanelRightOpen from '@lucide/svelte/icons/panel-right-open';
	import Settings from '@lucide/svelte/icons/settings';
	import Sun from '@lucide/svelte/icons/sun';
	import UserPlus from '@lucide/svelte/icons/user-plus';
	import Users from '@lucide/svelte/icons/users';
	import DoorOpen from '@lucide/svelte/icons/door-open';
	import { admin, rooms as roomsApi } from '#lib/api';
	import { account } from '#lib/account.svelte.ts';
	import {
		AvatarStack,
		Button,
		ConfirmDialog,
		Menu,
		Modal,
		Popover,
		toast,
		type MenuEntry
	} from '#lib/ui';
	import { goto } from '$app/navigation';
	import { copyText } from '#lib/clipboard.ts';
	import { session } from '#lib/session.svelte.ts';
	import { theme } from '#lib/theme.svelte.ts';
	import UserMenu from '#lib/components/shell/UserMenu.svelte';
	import type { RoomStore } from '#lib/room/room.svelte.ts';
	import { seatLabel, seatText } from '#lib/room/entry.ts';
	import { publicLinkState, type PublicLinkInput } from '#lib/room/share.ts';
	import DemoBanner from './DemoBanner.svelte';
	import InvitePanel from './InvitePanel.svelte';
	import RoomName from './RoomName.svelte';
	import SyncPill from './SyncPill.svelte';

	type Props = {
		store: RoomStore;
		theatre: boolean;
		onTheatre: () => void;
		onPeople: () => void;
		onSettings: () => void;
		/** A guest goes: back arrow (keeps the session) or "Leave" (ends it). */
		onGuestLeave: (forGood: boolean) => void;
	};
	let { store, theatre, onTheatre, onPeople, onSettings, onGuestLeave }: Props = $props();

	const users = $derived(store.members.map((m) => m.user));
	const guest = $derived(!!session.user?.guest);
	const seats = $derived(seatText(users.length, store.capacity));
	const seatsLabel = $derived(`People in this room: ${seatLabel(users.length, store.capacity)}`);

	/* ---- public link (PRODUCTION §12.4) ---- */

	let inviteOpen = $state(false);
	let inviteSheet = $state(false);
	let resetOpen = $state(false);
	let denied = $state<PublicLinkInput['denied']>(null);

	// Private mode: `/site` may not say whether links are allowed; an admin can look it up.
	let adminGuestLinks = $state<boolean | null>(null);
	$effect(() => {
		if (site.production || !session.isAdmin || site.info.guestLinks !== undefined) return;
		admin
			.getSiteSettings()
			.then((s) => (adminGuestLinks = s.guestLinks))
			.catch(() => {
				/* older server: no public links */
			});
	});

	const link = $derived(
		publicLinkState({
			mode: site.info.mode,
			guestLinks: site.info.guestLinks ?? adminGuestLinks,
			ownerLike: store.ownerLike,
			demo: store.demo,
			isOwner: !!store.room && store.room.ownerId === session.user?.id,
			isAdmin: session.isAdmin,
			limits: account.data ? account.data.limits : undefined,
			on: store.room?.settings.guestAccess ?? false,
			link: store.info?.guestLink ?? null,
			plans: site.info.plans,
			denied
		})
	);

	async function resetLink() {
		store.setInfo(await roomsApi.resetGuestLink(store.id));
		toast.success('New public link made. The old one no longer works.');
	}

	async function invite() {
		const ok = await copyText(`${location.origin}/room/${encodeURIComponent(store.id)}`);
		if (ok) toast.success('Link copied');
		else toast.error('Couldn’t copy the link. Copy it from the address bar instead.');
	}

	function askReset() {
		inviteOpen = inviteSheet = false;
		resetOpen = true;
	}

	const phoneMenu = $derived<MenuEntry[]>([
		...(guest
			? []
			: [
					link.shown
						? { label: 'Invite people…', icon: UserPlus, onSelect: () => (inviteSheet = true) }
						: { label: 'Copy invite link', icon: Link2, onSelect: () => void invite() }
				]),
		{ label: 'Room settings', icon: Settings, onSelect: onSettings },
		{ separator: true },
		{ heading: 'Theme' },
		{
			label: 'Dark',
			icon: Moon,
			checked: theme.pref === 'dark',
			onSelect: () => theme.set('dark')
		},
		{
			label: 'Light',
			icon: Sun,
			checked: theme.pref === 'light',
			onSelect: () => theme.set('light')
		},
		{
			label: 'System',
			icon: Monitor,
			checked: theme.pref === 'system',
			onSelect: () => theme.set('system')
		},
		{ separator: true },
		...(guest
			? [
					...(site.production && site.info.signupOpen
						? [
								{
									label: 'Create an account',
									icon: UserPlus,
									onSelect: () => void goto('/signup')
								}
							]
						: []),
					{ label: 'Leave', icon: DoorOpen, onSelect: () => onGuestLeave(true) }
				]
			: [{ label: 'Sign out', icon: LogOut, onSelect: () => void session.signOut() }])
	]);
</script>

<header
	class="flex h-11 items-center gap-1 border-b border-line bg-surface px-1.5 md:h-12 md:gap-2 md:px-3"
	data-testid="room-topbar"
>
	{#if guest}
		<Button
			variant="ghost"
			size="sm"
			icon={ArrowLeft}
			aria-label="Leave the room"
			tooltip="Leave the room"
			onclick={() => onGuestLeave(false)}
		/>
		<span class="hidden shrink-0 text-md font-semibold tracking-tight text-muted lg:block">
			{site.name}
		</span>
	{:else}
		<Button
			href="/"
			variant="ghost"
			size="sm"
			icon={ArrowLeft}
			aria-label="Back to rooms"
			tooltip="Back to rooms"
		/>
		<a
			href="/"
			class="hidden shrink-0 text-md font-semibold tracking-tight text-muted hover:text-text lg:block"
		>
			{site.name}
		</a>
	{/if}
	<span class="hidden h-5 w-px bg-line lg:block" aria-hidden="true"></span>

	<div class="flex min-w-0 flex-1 items-center">
		<RoomName {store} />
	</div>

	<!-- md+ -->
	<div class="hidden items-center gap-2 md:flex">
		{#if link.shown}
			<Popover bind:open={inviteOpen} label="Invite people" align="end" class="sm:w-96">
				{#snippet trigger(props)}
					<Button {...props} size="sm" icon={UserPlus}>Invite</Button>
				{/snippet}
				<InvitePanel {store} {link} bind:denied onReset={askReset} />
			</Popover>
		{:else if !guest}
			<Button size="sm" icon={UserPlus} onclick={invite}>Invite</Button>
		{/if}
		<SyncPill {store} />
		{#if theatre}
			<!-- The people strip shows everyone; with the sidebar hidden this is the reminder. -->
			<button
				type="button"
				class="inline-flex h-9 items-center rounded-full px-1 hover:bg-surface-2 max-lg:hidden"
				onclick={onPeople}
				aria-label={seatsLabel}
			>
				<AvatarStack {users} max={3} size="sm" />
			</button>
		{/if}
		<Button
			variant="ghost"
			size="sm"
			icon={theatre ? PanelRightOpen : PanelRightClose}
			aria-label={theatre ? 'Show sidebar' : 'Theatre mode'}
			tooltip={theatre ? 'Show sidebar (t)' : 'Theatre mode (t)'}
			aria-pressed={theatre}
			onclick={onTheatre}
			class="max-lg:hidden"
		/>
		<UserMenu onLeave={() => onGuestLeave(true)} />
	</div>

	<!-- phone -->
	<div class="flex items-center md:hidden">
		<SyncPill {store} compact />
		<button
			type="button"
			class="inline-flex h-9 items-center gap-1 rounded-full px-2 text-sm font-medium text-muted tabular hover:bg-surface-2"
			onclick={onPeople}
			aria-label={seatsLabel}
		>
			<Users size={16} strokeWidth={1.75} aria-hidden="true" />
			{seats}
		</button>
		<Menu items={phoneMenu} label="Room menu" size="sm" />
	</div>
</header>
{#if store.demo}<DemoBanner capacity={store.capacity} />{/if}

{#if link.shown}
	<Modal bind:open={inviteSheet} title="Invite people" size="md">
		<InvitePanel {store} {link} bind:denied onReset={askReset} />
	</Modal>
{/if}
<ConfirmDialog
	bind:open={resetOpen}
	title="Reset the public link?"
	message="The current link stops working and guests who are here now are removed. You get a new link to share."
	confirmLabel="Reset link"
	onConfirm={resetLink}
/>
