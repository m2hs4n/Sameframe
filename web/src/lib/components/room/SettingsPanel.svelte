<script lang="ts">
	/**
	 * Room settings (DESIGN §6.5): owner / admin edit; everyone else sees a read-only summary.
	 * Switches apply immediately over the socket; delete uses REST with type-to-confirm.
	 */
	import { goto } from '$app/navigation';
	import Check from '@lucide/svelte/icons/check';
	import X from '@lucide/svelte/icons/x';
	import { rooms as roomsApi, type RoomSettings } from '#lib/api';
	import { Button, ConfirmDialog, Field, Input, Switch, toast } from '#lib/ui';
	import { site } from '#lib/site.svelte.ts';
	import type { RoomStore } from '#lib/room/room.svelte.ts';

	type Props = { store: RoomStore; class?: string };
	let { store, class: klass = '' }: Props = $props();

	const ALL_ROWS: { key: keyof RoomSettings; label: string; description?: string }[] = [
		{ key: 'defaultControl', label: 'Members can control playback' },
		{ key: 'defaultQueue', label: 'Members can edit the queue' },
		{ key: 'defaultChat', label: 'Members can chat' },
		{
			key: 'defaultCall',
			label: 'Members can use mic and camera',
			description: 'Join the room’s voice and video call.'
		},
		{ key: 'autoplayNext', label: 'Play the next item automatically' },
		{ key: 'listed', label: 'Show on everyone’s dashboard' },
		{
			key: 'locked',
			label: 'Lock room (no new people)',
			description: 'People who joined before can still come back.'
		}
	];
	const DEMO_ROWS: (keyof RoomSettings)[] = ['defaultControl', 'defaultChat', 'locked'];
	// Rooms are never listed in production mode (PRODUCTION §5.3); a demo room has one film and no calls.
	const ROWS = $derived(
		ALL_ROWS.filter(
			({ key }) =>
				(key !== 'listed' || !site.production) &&
				(key !== 'defaultCall' || store.callsAvailable) &&
				(!store.demo || DEMO_ROWS.includes(key))
		)
	);

	const editable = $derived(store.ownerLike);
	const settings = $derived(store.room?.settings);

	// Follows the room name; editable locally until saved.
	let name = $derived(store.room?.name ?? '');
	const nameError = $derived(
		name.trim().length === 0
			? 'Enter a name.'
			: name.trim().length > 60
				? 'At most 60 characters.'
				: null
	);

	function saveName() {
		const n = name.trim();
		if (nameError || n === store.room?.name) return;
		if (store.updateRoom({ name: n })) toast.success('Room renamed');
	}

	function set(key: keyof RoomSettings, value: boolean) {
		store.updateRoom({ settings: { [key]: value } });
	}

	let deleteOpen = $state(false);
	async function remove() {
		await roomsApi.deleteRoom(store.id);
		toast.success(`Deleted “${store.room?.name ?? 'room'}”`);
		await goto('/', { replace: true });
	}
</script>

<div
	class={['flex min-h-0 flex-col overflow-y-auto overscroll-contain p-4', klass]}
	data-testid="settings-panel"
>
	{#if settings}
		{#if editable}
			{#if !store.demo}
				<form
					class="flex items-end gap-2"
					onsubmit={(e) => {
						e.preventDefault();
						saveName();
					}}
				>
					<Field
						label="Room name"
						error={name !== store.room?.name ? nameError : null}
						class="flex-1"
					>
						{#snippet children(props)}
							<Input {...props} bind:value={name} maxlength={60} onblur={saveName} />
						{/snippet}
					</Field>
				</form>
			{/if}

			<div class={['flex flex-col divide-y divide-line', !store.demo && 'mt-4']}>
				{#each ROWS as row (row.key)}
					<Switch
						label={row.label}
						description={row.description}
						checked={settings[row.key]}
						onCheckedChange={(v) => set(row.key, v)}
					/>
				{/each}
			</div>

			<section class="mt-6 rounded-card border border-danger/30 p-4">
				<h3 class="text-base font-semibold text-danger">Danger zone</h3>
				<p class="mt-1 text-sm text-muted">
					Deleting the room disconnects everyone and removes its queue and chat.
				</p>
				<Button variant="danger" class="mt-3" onclick={() => (deleteOpen = true)}>
					Delete room
				</Button>
			</section>
		{:else}
			<p class="text-sm text-muted">Only the room owner can change these.</p>
			<dl class="mt-3 flex flex-col divide-y divide-line">
				{#each ROWS as row (row.key)}
					<div class="flex min-h-10 items-center justify-between gap-4 py-2">
						<dt class="text-base">{row.label}</dt>
						<dd class={settings[row.key] ? 'text-ok' : 'text-faint'}>
							{#if settings[row.key]}
								<Check size={18} aria-label="Yes" />
							{:else}
								<X size={18} aria-label="No" />
							{/if}
						</dd>
					</div>
				{/each}
			</dl>
		{/if}
	{/if}
</div>

<ConfirmDialog
	bind:open={deleteOpen}
	title="Delete “{store.room?.name ?? ''}”?"
	message="Everyone in it will be disconnected and its queue and chat are lost. This can’t be undone."
	confirmLabel="Delete room"
	requireText={store.room?.name}
	onConfirm={remove}
/>
