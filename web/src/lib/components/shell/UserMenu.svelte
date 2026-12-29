<script lang="ts">
	import DoorOpen from '@lucide/svelte/icons/door-open';
	import LogOut from '@lucide/svelte/icons/log-out';
	import Monitor from '@lucide/svelte/icons/monitor';
	import Moon from '@lucide/svelte/icons/moon';
	import Sun from '@lucide/svelte/icons/sun';
	import UserPlus from '@lucide/svelte/icons/user-plus';
	import UserRound from '@lucide/svelte/icons/user-round';
	import { goto } from '$app/navigation';
	import { Avatar, Menu, type MenuEntry } from '#lib/ui';
	import { session } from '#lib/session.svelte.ts';
	import { site } from '#lib/site.svelte.ts';
	import { theme } from '#lib/theme.svelte.ts';

	type Props = {
		size?: 'sm' | 'md';
		/** A guest ends the visit (the room shows its goodbye page). */
		onLeave?: () => void;
	};
	let { size = 'md', onLeave }: Props = $props();

	const user = $derived(session.user);
	const items = $derived<MenuEntry[]>([
		...(user?.guest
			? [{ heading: `${user.displayName} · guest` }]
			: [
					{ heading: user ? `${user.displayName} · @${user.username}` : 'Account' },
					{ label: 'Profile', icon: UserRound, onSelect: () => void goto('/settings') }
				]),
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
		...(user?.guest
			? [
					...(site.production && site.info.signupOpen
						? [
								{
									// /signup ends the guest session first (PRODUCTION §3.3).
									label: 'Create an account',
									icon: UserPlus,
									onSelect: () => void goto('/signup')
								}
							]
						: []),
					{
						label: 'Leave',
						icon: DoorOpen,
						onSelect: () => (onLeave ? onLeave() : void session.signOut())
					}
				]
			: [{ label: 'Sign out', icon: LogOut, onSelect: () => void session.signOut() }])
	]);
</script>

<Menu {items} label="Account menu">
	{#snippet trigger(props)}
		<button
			{...props}
			type="button"
			aria-label="Account menu"
			class="inline-flex size-11 items-center justify-center rounded-full transition-opacity duration-150 hover:opacity-90 sm:size-10"
		>
			{#if user}
				<Avatar
					name={user.displayName}
					color={user.avatarColor}
					size={size === 'sm' ? 'md' : 'md'}
					decorative
				/>
			{/if}
		</button>
	{/snippet}
</Menu>
