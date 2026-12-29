<script lang="ts">
	import { goto } from '$app/navigation';
	import { errorMessage, rooms, type RoomInfo } from '#lib/api';
	import { Button, Field, Input, Modal, Switch } from '#lib/ui';
	import { account } from '#lib/account.svelte.ts';
	import { site } from '#lib/site.svelte.ts';
	import { checkRoomName } from '#lib/validate.ts';
	import { isPlanRequired, showPlanRequired } from '#lib/plan-required.ts';

	type Props = {
		open?: boolean;
		/** Called after creation. Default: navigate into the new room. */
		oncreated?: (room: RoomInfo) => void;
	};
	let { open = $bindable(false), oncreated }: Props = $props();

	let name = $state('');
	let listed = $state(false);
	let defaultControl = $state(true);
	let defaultQueue = $state(true);
	let defaultChat = $state(true);
	let defaultCall = $state(true);
	let touched = $state(false);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let nameEl = $state<HTMLInputElement | null>(null);

	$effect(() => {
		if (open) {
			name = '';
			listed = false;
			defaultControl = defaultQueue = defaultChat = defaultCall = true;
			touched = false;
			error = null;
		}
	});

	/** Production: not every plan has calls (PRODUCTION §4.2). */
	const calls = $derived(account.data?.limits?.calls ?? true);

	const nameError = $derived(checkRoomName(name));

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		touched = true;
		if (nameError || busy) return;
		busy = true;
		error = null;
		try {
			const room = await rooms.createRoom({
				name: name.trim(),
				settings: { listed, defaultControl, defaultQueue, defaultChat, defaultCall }
			});
			open = false;
			if (oncreated) oncreated(room);
			else await goto(`/room/${encodeURIComponent(room.id)}`);
		} catch (err) {
			if (isPlanRequired(err)) {
				open = false;
				showPlanRequired(err);
			} else error = errorMessage(err);
		} finally {
			busy = false;
		}
	}
</script>

<Modal bind:open title="New room" initialFocus={nameEl}>
	<form id="new-room" class="flex flex-col gap-5" onsubmit={submit} novalidate>
		<Field label="Name" error={touched ? nameError : null}>
			{#snippet children(a)}
				<Input
					{...a}
					bind:ref={nameEl}
					bind:value={name}
					maxlength={60}
					placeholder="Movie night"
					autocomplete="off"
				/>
			{/snippet}
		</Field>
		<!-- Rooms are never listed in production mode (PRODUCTION §5.3). -->
		{#if !site.production}
			<Switch
				bind:checked={listed}
				label="Show on everyone’s dashboard"
				description="Anyone signed in can find and join it."
			/>
		{/if}
		<fieldset class="flex flex-col gap-1 border-t border-line pt-4">
			<legend class="mb-1 text-sm font-medium text-muted">Members can</legend>
			<Switch
				bind:checked={defaultControl}
				label="Control playback"
				description="Play, pause and seek for everyone."
			/>
			<Switch
				bind:checked={defaultQueue}
				label="Edit the queue"
				description="Add, remove and reorder media."
			/>
			<Switch bind:checked={defaultChat} label="Chat" />
			{#if calls}
				<Switch
					bind:checked={defaultCall}
					label="Use mic and camera"
					description="Join the room’s voice and video call."
				/>
			{/if}
			<p class="mt-1 text-sm text-faint">You can change these for each person later.</p>
		</fieldset>
		{#if error}<p class="text-sm text-danger" role="alert">{error}</p>{/if}
	</form>
	{#snippet footer()}
		<Button variant="ghost" onclick={() => (open = false)}>Cancel</Button>
		<Button type="submit" form="new-room" variant="primary" loading={busy}>Create room</Button>
	{/snippet}
</Modal>
