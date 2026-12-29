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
	import { AvatarStack, Button, Menu, toast, type MenuEntry } from '#lib/ui';
	import { copyText } from '#lib/clipboard.ts';
	import { session } from '#lib/session.svelte.ts';
	import { theme } from '#lib/theme.svelte.ts';
	import UserMenu from '#lib/components/shell/UserMenu.svelte';
	import type { RoomStore } from '#lib/room/room.svelte.ts';
	import RoomName from './RoomName.svelte';
	import SyncPill from './SyncPill.svelte';

	type Props = {
		store: RoomStore;
		theatre: boolean;
		onTheatre: () => void;
		onPeople: () => void;
		onSettings: () => void;
	};
	let { store, theatre, onTheatre, onPeople, onSettings }: Props = $props();

	const users = $derived(store.members.map((m) => m.user));

	async function invite() {
		const ok = await copyText(`${location.origin}/room/${encodeURIComponent(store.id)}`);
		if (ok) toast.success('Link copied');
		else toast.error('Couldn’t copy the link. Copy it from the address bar instead.');
	}

	const phoneMenu = $derived<MenuEntry[]>([
		{ label: 'Copy invite link', icon: Link2, onSelect: () => void invite() },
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
		{ label: 'Sign out', icon: LogOut, onSelect: () => void session.signOut() }
	]);
</script>

<header
	class="flex h-11 items-center gap-1 border-b border-line bg-surface px-1.5 md:h-12 md:gap-2 md:px-3"
	data-testid="room-topbar"
>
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
	<span class="hidden h-5 w-px bg-line lg:block" aria-hidden="true"></span>

	<div class="flex min-w-0 flex-1 items-center">
		<RoomName {store} />
	</div>

	<!-- md+ -->
	<div class="hidden items-center gap-2 md:flex">
		<Button size="sm" icon={UserPlus} onclick={invite}>Invite</Button>
		<SyncPill {store} />
		{#if theatre}
			<!-- The people strip shows everyone; with the sidebar hidden this is the reminder. -->
			<button
				type="button"
				class="inline-flex h-9 items-center rounded-full px-1 hover:bg-surface-2 max-lg:hidden"
				onclick={onPeople}
				aria-label="People in this room: {users.length}"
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
		<UserMenu />
	</div>

	<!-- phone -->
	<div class="flex items-center md:hidden">
		<SyncPill {store} compact />
		<button
			type="button"
			class="inline-flex h-9 items-center gap-1 rounded-full px-2 text-sm font-medium text-muted tabular hover:bg-surface-2"
			onclick={onPeople}
			aria-label="People in this room: {users.length}"
		>
			<Users size={16} strokeWidth={1.75} aria-hidden="true" />
			{users.length}
		</button>
		<Menu items={phoneMenu} label="Room menu" size="sm" />
	</div>
</header>
