<script lang="ts">
	import { goto } from '$app/navigation';
	import Plus from '@lucide/svelte/icons/plus';
	import Tv from '@lucide/svelte/icons/tv';
	import { errorMessage, rooms as roomsApi, type RoomInfo, type RoomsList } from '#lib/api';
	import { Button, ConfirmDialog, EmptyState, ErrorState, toast } from '#lib/ui';
	import { session } from '#lib/session.svelte.ts';
	import PageHeader from '#lib/components/PageHeader.svelte';
	import JoinRoomForm from '#lib/components/rooms/JoinRoomForm.svelte';
	import NewRoomModal from '#lib/components/rooms/NewRoomModal.svelte';
	import RenameRoomModal from '#lib/components/rooms/RenameRoomModal.svelte';
	import RoomCard from '#lib/components/rooms/RoomCard.svelte';
	import RoomCardSkeleton from '#lib/components/rooms/RoomCardSkeleton.svelte';
	import PlanStatusCard from '#lib/components/billing/PlanStatusCard.svelte';
	import { account } from '#lib/account.svelte.ts';
	import { site } from '#lib/site.svelte.ts';

	const REFRESH_MS = 30_000;

	let data = $state<RoomsList | null>(null);
	let loadError = $state<string | null>(null);

	async function load() {
		try {
			data = await roomsApi.listRooms();
			loadError = null;
		} catch (e) {
			// Keep showing stale data on background refresh failures.
			if (!data) loadError = errorMessage(e);
		}
	}

	// Initial load + light polling while visible (online counts / now playing change).
	$effect(() => {
		void load();
		const timer = setInterval(() => {
			if (document.visibilityState === 'visible') void load();
		}, REFRESH_MS);
		const onVisible = () => document.visibilityState === 'visible' && void load();
		document.addEventListener('visibilitychange', onVisible);
		return () => {
			clearInterval(timer);
			document.removeEventListener('visibilitychange', onVisible);
		};
	});

	const userId = $derived(session.user?.id);
	const isAdmin = $derived(session.isAdmin);

	// Production (PRODUCTION §12.3): the plan decides; the account says how many rooms are used.
	const production = $derived(site.production);
	$effect(() => {
		if (production && userId && !isAdmin) void account.ensure(userId);
	});
	const limits = $derived(production && !isAdmin ? (account.data?.limits ?? null) : null);
	const roomsUsed = $derived(account.data?.usage.rooms ?? 0);
	/** Shown in production mode without an active plan (once the account is known). */
	const noPlan = $derived(production && !isAdmin && !!account.data && !account.hasPlan);
	const atLimit = $derived(!!limits && limits.maxRooms > 0 && roomsUsed >= limits.maxRooms);
	const canCreate = $derived(session.can('createRooms') && !atLimit);
	/** Production: the button stays and says why it can't be used (DESIGN §1.4). */
	const createReason = $derived(
		!production || isAdmin || canCreate
			? null
			: atLimit
				? `Your plan allows ${limits!.maxRooms} ${limits!.maxRooms === 1 ? 'room' : 'rooms'}. Delete one, or choose a bigger plan.`
				: 'Creating rooms needs a plan.'
	);

	const sections = $derived(
		data
			? [
					{ key: 'mine', title: 'Your rooms', rooms: data.mine },
					{ key: 'recent', title: 'Recently visited', rooms: data.recent },
					{ key: 'listed', title: 'Open rooms', rooms: data.listed }
				].filter((s) => s.rooms.length > 0)
			: []
	);

	let newOpen = $state(false);
	let renameOpen = $state(false);
	let deleteOpen = $state(false);
	let target = $state<RoomInfo | null>(null);

	function patchRoom(updated: RoomInfo) {
		if (!data) return;
		const swap = (list: RoomInfo[]) =>
			list.map((r) => (r.id === updated.id ? { ...r, ...updated } : r));
		data = { mine: swap(data.mine), recent: swap(data.recent), listed: swap(data.listed) };
	}

	function removeRoom(id: string) {
		if (!data) return;
		const drop = (list: RoomInfo[]) => list.filter((r) => r.id !== id);
		data = { mine: drop(data.mine), recent: drop(data.recent), listed: drop(data.listed) };
	}

	async function onCreated(room: RoomInfo) {
		void account.refresh();
		await goto(`/room/${encodeURIComponent(room.id)}`);
	}

	async function confirmDelete() {
		if (!target) return;
		await roomsApi.deleteRoom(target.id);
		removeRoom(target.id);
		toast.success(`Deleted “${target.name}”`);
		if (production) void account.refresh();
	}
</script>

<svelte:head><title>{site.title('Rooms')}</title></svelte:head>

<PageHeader title="Rooms">
	{#snippet actions()}
		{#if limits && !noPlan}
			<span class="text-sm text-muted tabular" aria-live="polite">
				{roomsUsed} of {limits.maxRooms}
				{limits.maxRooms === 1 ? 'room' : 'rooms'}
			</span>
		{/if}
		{#if canCreate}
			<Button variant="primary" icon={Plus} onclick={() => (newOpen = true)}>New room</Button>
		{:else if createReason}
			<Button variant="primary" icon={Plus} disabledReason={createReason}>New room</Button>
		{/if}
	{/snippet}
</PageHeader>

{#if noPlan && account.data}
	<PlanStatusCard subscription={account.data.subscription} demo={site.info.demo} class="mt-5" />
{/if}
{#if atLimit && !noPlan}
	<p class="mt-3 text-sm text-muted sm:text-right">
		{createReason}
		<a href="/billing" class="font-medium text-info hover:underline">See plans</a>
	</p>
{/if}

<JoinRoomForm class="mt-4 w-full sm:max-w-md" />

<div class="mt-8 flex flex-col gap-10">
	{#if loadError}
		<ErrorState title="Couldn’t load rooms" message={loadError} onRetry={load} />
	{:else if !data}
		<section aria-busy="true" aria-label="Loading rooms">
			<div class="mb-3 h-6 w-32 shimmer rounded"></div>
			<div class="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3">
				{#each [0, 1, 2] as i (i)}<RoomCardSkeleton />{/each}
			</div>
		</section>
	{:else if sections.length === 0}
		{#if canCreate}
			<EmptyState icon={Tv} title="No rooms yet. Create one and send the link to your friends.">
				<Button variant="primary" icon={Plus} onclick={() => (newOpen = true)}>New room</Button>
			</EmptyState>
		{:else}
			<EmptyState
				icon={Tv}
				title="No rooms yet."
				description="Ask a friend for a room link and paste it above to join."
			/>
		{/if}
	{:else}
		{#each sections as section (section.key)}
			<section aria-labelledby="sec-{section.key}">
				<h2 id="sec-{section.key}" class="mb-3 flex items-baseline gap-2 text-md font-semibold">
					{section.title}
					<span class="text-sm font-normal text-faint tabular">{section.rooms.length}</span>
				</h2>
				<ul class="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3">
					{#each section.rooms as room (room.id)}
						<li>
							<RoomCard
								{room}
								canManage={room.ownerId === userId || isAdmin}
								owned={room.ownerId === userId}
								onRename={(r) => {
									target = r;
									renameOpen = true;
								}}
								onSettings={(r) => void goto(`/room/${encodeURIComponent(r.id)}?panel=settings`)}
								onDelete={(r) => {
									target = r;
									deleteOpen = true;
								}}
							/>
						</li>
					{/each}
				</ul>
			</section>
		{/each}
	{/if}
</div>

<NewRoomModal bind:open={newOpen} oncreated={production ? onCreated : undefined} />
<RenameRoomModal bind:open={renameOpen} room={target} onrenamed={patchRoom} />
<ConfirmDialog
	bind:open={deleteOpen}
	title="Delete “{target?.name ?? ''}”?"
	message="Everyone in it will be disconnected and its queue and chat are lost. This can’t be undone."
	confirmLabel="Delete room"
	onConfirm={confirmDelete}
/>
