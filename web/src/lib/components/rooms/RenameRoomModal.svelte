<script lang="ts">
	import { errorMessage, rooms, type RoomInfo } from '#lib/api';
	import { Button, Field, Input, Modal, toast } from '#lib/ui';
	import { checkRoomName } from '#lib/validate.ts';

	type Props = { open?: boolean; room: RoomInfo | null; onrenamed?: (room: RoomInfo) => void };
	let { open = $bindable(false), room, onrenamed }: Props = $props();

	let name = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);
	let inputEl = $state<HTMLInputElement | null>(null);

	$effect(() => {
		if (open && room) {
			name = room.name;
			error = null;
			queueMicrotask(() => inputEl?.select());
		}
	});

	const nameError = $derived(checkRoomName(name));

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		if (!room || nameError || busy) return;
		if (name.trim() === room.name) {
			open = false;
			return;
		}
		busy = true;
		try {
			const updated = await rooms.updateRoom(room.id, { name: name.trim() });
			onrenamed?.(updated);
			toast.success('Room renamed');
			open = false;
		} catch (err) {
			error = errorMessage(err);
		} finally {
			busy = false;
		}
	}
</script>

<Modal bind:open title="Rename room" size="sm" initialFocus={inputEl}>
	<form id="rename-room" onsubmit={submit} novalidate>
		<Field label="Name" error={error ?? (name ? nameError : null)}>
			{#snippet children(a)}
				<Input {...a} bind:ref={inputEl} bind:value={name} maxlength={60} autocomplete="off" />
			{/snippet}
		</Field>
	</form>
	{#snippet footer()}
		<Button variant="ghost" onclick={() => (open = false)}>Cancel</Button>
		<Button
			type="submit"
			form="rename-room"
			variant="primary"
			loading={busy}
			disabled={!!nameError}
		>
			Save
		</Button>
	{/snippet}
</Modal>
