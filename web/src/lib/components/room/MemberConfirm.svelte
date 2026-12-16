<script lang="ts">
	/** The one ban / transfer confirmation of the room (People tab and tile menu share it). */
	import { ConfirmDialog } from '#lib/ui';
	import type { RoomStore } from '#lib/room/room.svelte.ts';
	import { memberConfirm } from './member-actions.svelte';

	let { store }: { store: RoomStore } = $props();

	const name = $derived(memberConfirm.member?.user.name ?? '');
	const ban = $derived(memberConfirm.kind === 'ban');
</script>

<ConfirmDialog
	bind:open={memberConfirm.open}
	title={ban ? `Ban ${name}?` : `Make ${name} the owner?`}
	message={ban
		? 'They are removed now and can’t come back until someone unbans them.'
		: 'You become a moderator. Only the new owner can undo this.'}
	confirmLabel={ban ? 'Ban' : 'Transfer ownership'}
	danger={ban}
	onConfirm={() => {
		const m = memberConfirm.member;
		if (!m) return;
		if (ban) store.ban(m.user.id);
		else store.transfer(m.user.id);
	}}
/>
