<script lang="ts">
	import Lock from '@lucide/svelte/icons/lock';
	import Pencil from '@lucide/svelte/icons/pencil';
	import Play from '@lucide/svelte/icons/play';
	import Settings from '@lucide/svelte/icons/settings';
	import Trash2 from '@lucide/svelte/icons/trash-2';
	import type { RoomInfo } from '#lib/api';
	import { Avatar, Menu, Time } from '#lib/ui';
	import RoomThumb from './RoomThumb.svelte';

	type Props = {
		room: RoomInfo;
		/** Show the ⋯ menu (owner or admin). */
		canManage?: boolean;
		/** The viewer owns the room (wording of the "plan ended" state). */
		owned?: boolean;
		onRename?: (room: RoomInfo) => void;
		onSettings?: (room: RoomInfo) => void;
		onDelete?: (room: RoomInfo) => void;
	};

	let { room, canManage = false, owned = false, onRename, onSettings, onDelete }: Props = $props();
	const href = $derived(`/room/${encodeURIComponent(room.id)}`);
</script>

<article
	class="group relative flex flex-col overflow-hidden rounded-card border border-line bg-surface transition-colors duration-150 ease-out hover:border-faint/50 has-[a.card-link:focus-visible]:outline-2 has-[a.card-link:focus-visible]:outline-offset-2 has-[a.card-link:focus-visible]:outline-accent"
>
	<div class={['relative', room.suspended && 'opacity-45 grayscale']}>
		<RoomThumb nowPlaying={room.nowPlaying} />
		<div class="absolute inset-x-2 top-2 flex items-start justify-end gap-1.5">
			{#if room.demo}
				<span
					class="mr-auto inline-flex h-6 items-center rounded-full bg-black/65 px-2.5 text-xs font-medium text-white backdrop-blur-sm"
				>
					Demo
				</span>
			{/if}
			{#if room.settings.locked}
				<span
					class="inline-flex size-7 items-center justify-center rounded-full bg-black/65 text-white backdrop-blur-sm"
					title="Locked: no new people can join"
				>
					<Lock size={14} strokeWidth={2} aria-hidden="true" />
					<span class="sr-only">Locked</span>
				</span>
			{/if}
		</div>
		{#if room.online > 0}
			<span
				class="absolute bottom-2 left-2 inline-flex h-6 items-center gap-1.5 rounded-full bg-black/70 px-2.5 text-xs font-medium text-white backdrop-blur-sm"
			>
				<span class="size-1.5 rounded-full bg-media-ok" aria-hidden="true"></span>
				<span class="tabular">{room.online} watching</span>
			</span>
		{/if}
	</div>

	{#if room.suspended}
		<p
			class="relative z-10 flex items-center gap-1.5 border-b border-line bg-surface-2 px-3 py-2 text-sm text-muted"
		>
			{#if owned}
				Plan ended —
				<a href="/billing" class="font-medium text-info hover:underline">renew to reopen</a>
			{:else}
				Paused until its owner renews their plan
			{/if}
		</p>
	{/if}

	<div class={['flex items-start gap-2 p-3 pr-2', room.suspended && 'opacity-60']}>
		<div class="flex min-w-0 flex-1 flex-col gap-1">
			<h3 class="truncate text-md font-semibold">
				<a {href} class="card-link outline-none after:absolute after:inset-0 after:content-['']">
					{room.name}
				</a>
			</h3>
			<p class="flex min-w-0 items-center gap-1.5 text-sm text-muted">
				{#if room.nowPlaying}
					<Play
						size={12}
						strokeWidth={2}
						class="shrink-0 fill-current text-accent"
						aria-hidden="true"
					/>
					<span class="sr-only">Now playing:</span>
					<span class="truncate">{room.nowPlaying.title}</span>
				{:else}
					<span class="truncate text-faint">Nothing playing</span>
				{/if}
			</p>
			<div class="mt-1 flex min-w-0 items-center gap-1.5 text-sm text-muted">
				<Avatar name={room.owner.name} color={room.owner.avatarColor} size="xs" decorative />
				<span class="truncate">{room.owner.name}</span>
				{#if room.online === 0}
					<span aria-hidden="true" class="text-faint">·</span>
					<span class="relative z-10 shrink-0 text-faint"><Time ts={room.lastActiveAt} /></span>
				{/if}
			</div>
		</div>
		{#if canManage}
			<div class="relative z-10 -mt-1">
				<Menu
					label="Room options for {room.name}"
					items={[
						// A demo room's name is fixed (PRODUCTION §6).
						...(room.demo
							? []
							: [{ label: 'Rename', icon: Pencil, onSelect: () => onRename?.(room) }]),
						{ label: 'Settings', icon: Settings, onSelect: () => onSettings?.(room) },
						{ separator: true },
						{ label: 'Delete', icon: Trash2, danger: true, onSelect: () => onDelete?.(room) }
					]}
				/>
			</div>
		{/if}
	</div>
</article>
