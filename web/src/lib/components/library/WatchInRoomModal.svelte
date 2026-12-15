<script lang="ts">
	import { goto } from '$app/navigation';
	import ChevronRight from '@lucide/svelte/icons/chevron-right';
	import Lock from '@lucide/svelte/icons/lock';
	import Plus from '@lucide/svelte/icons/plus';
	import Tv from '@lucide/svelte/icons/tv';
	import { errorMessage, rooms, type RoomInfo, type RoomsList } from '#lib/api';
	import { Avatar, Button, EmptyState, ErrorState, Modal, Skeleton, Spinner, toast } from '#lib/ui';
	import { session } from '#lib/session.svelte.ts';
	import NewRoomModal from '#lib/components/rooms/NewRoomModal.svelte';
	import RoomThumb from '#lib/components/rooms/RoomThumb.svelte';
	import { queueInRoom } from './watch';

	type Props = {
		open?: boolean;
		/** The library file to play. */
		file: { id: string; name: string } | null;
	};
	let { open = $bindable(false), file }: Props = $props();

	let data = $state<RoomsList | null>(null);
	let error = $state<string | null>(null);
	let busyId = $state<string | null>(null);
	let newOpen = $state(false);

	async function load() {
		error = null;
		try {
			data = await rooms.listRooms();
		} catch (e) {
			error = errorMessage(e);
		}
	}

	$effect(() => {
		if (open) {
			busyId = null;
			void load();
		}
	});

	const sections = $derived(
		data
			? [
					{ key: 'mine', title: 'Your rooms', rooms: data.mine },
					{ key: 'recent', title: 'Recently visited', rooms: data.recent },
					{ key: 'listed', title: 'Open rooms', rooms: data.listed }
				].filter((s) => s.rooms.length)
			: []
	);

	async function watch(room: RoomInfo) {
		if (!file || busyId) return;
		busyId = room.id;
		try {
			const { mode } = await queueInRoom(room.id, file.id);
			toast.success(
				mode === 'now'
					? `Playing “${file.name}” in ${room.name}`
					: `Added “${file.name}” to the queue in ${room.name}`
			);
			open = false;
			await goto(`/room/${encodeURIComponent(room.id)}`);
		} catch (e) {
			toast.error(e instanceof Error ? e.message : errorMessage(e));
		} finally {
			busyId = null;
		}
	}
</script>

<Modal
	bind:open
	title="Watch in room"
	description={file ? `Pick a room to play “${file.name}” in.` : undefined}
	size="md"
	dismissible={!busyId}
>
	<div class="-mx-2 flex flex-col gap-5">
		{#if error}
			<ErrorState compact title="Couldn’t load rooms" message={error} onRetry={load} />
		{:else if !data}
			<div class="flex flex-col gap-2 px-2" aria-busy="true" aria-label="Loading rooms">
				{#each [0, 1, 2] as i (i)}
					<div class="flex items-center gap-3 py-1">
						<Skeleton class="h-10 w-16" rounded="control" />
						<div class="flex flex-1 flex-col gap-1.5">
							<Skeleton class="h-4 w-1/2" />
							<Skeleton class="h-3 w-1/3" />
						</div>
					</div>
				{/each}
			</div>
		{:else if sections.length === 0}
			<EmptyState
				compact
				icon={Tv}
				title="You have no rooms yet."
				description={session.can('createRooms')
					? 'Create one to watch this with friends.'
					: 'Ask a friend for a room link first.'}
			/>
		{:else}
			{#each sections as section (section.key)}
				<section aria-labelledby="watch-{section.key}">
					<h3 id="watch-{section.key}" class="mb-1 px-2 text-sm font-medium text-muted">
						{section.title}
					</h3>
					<ul class="flex flex-col">
						{#each section.rooms as room (room.id)}
							<li>
								<button
									type="button"
									class="flex min-h-14 w-full items-center gap-3 rounded-control px-2 py-1.5 text-left transition-colors duration-100 hover:bg-surface-2 disabled:opacity-60"
									disabled={!!busyId}
									aria-busy={busyId === room.id}
									onclick={() => watch(room)}
								>
									<div class="w-16 shrink-0 overflow-hidden rounded-[6px]">
										<RoomThumb nowPlaying={room.nowPlaying} />
									</div>
									<span class="flex min-w-0 flex-1 flex-col">
										<span class="flex min-w-0 items-center gap-1.5 font-medium">
											<span class="truncate">{room.name}</span>
											{#if room.settings.locked}<Lock
													size={12}
													strokeWidth={2}
													class="shrink-0 text-faint"
													aria-label="Locked"
												/>{/if}
										</span>
										<span class="flex min-w-0 items-center gap-1.5 text-sm text-muted">
											<Avatar
												name={room.owner.name}
												color={room.owner.avatarColor}
												size="xs"
												decorative
											/>
											<span class="truncate">{room.owner.name}</span>
											{#if room.online > 0}
												<span class="shrink-0 text-ok">· {room.online} watching</span>
											{:else if room.nowPlaying}
												<span class="truncate text-faint">· {room.nowPlaying.title}</span>
											{/if}
										</span>
									</span>
									{#if busyId === room.id}
										<Spinner size={18} />
									{:else}
										<ChevronRight
											size={18}
											strokeWidth={1.75}
											class="shrink-0 text-faint"
											aria-hidden="true"
										/>
									{/if}
								</button>
							</li>
						{/each}
					</ul>
				</section>
			{/each}
		{/if}
	</div>
	{#snippet footer()}
		<Button variant="ghost" onclick={() => (open = false)} disabled={!!busyId}>Cancel</Button>
		{#if session.can('createRooms')}
			<Button icon={Plus} onclick={() => (newOpen = true)} disabled={!!busyId}>New room</Button>
		{/if}
	{/snippet}
</Modal>

<NewRoomModal bind:open={newOpen} oncreated={(room) => void watch(room)} />
