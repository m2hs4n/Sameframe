<script lang="ts">
	import LogOut from '@lucide/svelte/icons/log-out';
	import Monitor from '@lucide/svelte/icons/monitor';
	import Moon from '@lucide/svelte/icons/moon';
	import Sun from '@lucide/svelte/icons/sun';
	import UserRound from '@lucide/svelte/icons/user-round';
	import { goto } from '$app/navigation';
	import { Avatar, Menu, type MenuEntry } from '#lib/ui';
	import { session } from '#lib/session.svelte.ts';
	import { theme } from '#lib/theme.svelte.ts';

	type Props = { size?: 'sm' | 'md' };
	let { size = 'md' }: Props = $props();

	const user = $derived(session.user);
	const items = $derived<MenuEntry[]>([
		{ heading: user ? `${user.displayName} · @${user.username}` : 'Account' },
		{ label: 'Profile', icon: UserRound, onSelect: () => void goto('/settings') },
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
