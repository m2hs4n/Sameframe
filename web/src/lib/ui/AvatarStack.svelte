<script lang="ts">
	import type { UserRef } from '../api/types';
	import Avatar, { type AvatarSize } from './Avatar.svelte';

	type Props = {
		users: Pick<UserRef, 'id' | 'name' | 'avatarColor'>[];
		/** Avatars shown before "+N". */
		max?: number;
		size?: AvatarSize;
		class?: string;
	};

	let { users, max = 3, size = 'sm', class: klass = '' }: Props = $props();

	const shown = $derived(users.slice(0, max));
	const extra = $derived(Math.max(0, users.length - max));
	const label = $derived(users.map((u) => u.name).join(', '));
	const extraSize: Record<AvatarSize, string> = {
		xs: 'h-5 text-[9px]',
		sm: 'h-6 text-[10px]',
		md: 'h-8 text-xs',
		lg: 'h-10 text-sm',
		xl: 'h-16 text-lg'
	};
</script>

<span class={['inline-flex items-center', klass]} role="img" aria-label={label}>
	{#each shown as u, i (u.id)}
		<Avatar
			name={u.name}
			color={u.avatarColor}
			{size}
			ring
			decorative
			class={i > 0 ? '-ml-1.5' : ''}
		/>
	{/each}
	{#if extra > 0}
		<span
			class={[
				'-ml-1.5 inline-flex min-w-6 items-center justify-center rounded-full bg-surface-3 px-1.5 font-semibold text-muted tabular ring-2 ring-bg',
				extraSize[size]
			]}
			aria-hidden="true"
		>
			+{extra}
		</span>
	{/if}
</span>
