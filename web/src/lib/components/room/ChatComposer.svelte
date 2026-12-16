<script lang="ts">
	/**
	 * Message field: Enter sends, Shift+Enter adds a line; disabled with a reason without `chat`.
	 * The smiley next to it sends a reaction over the picture (DESIGN §8.3).
	 */
	import SendHorizontal from '@lucide/svelte/icons/send-horizontal';
	import { Button, Textarea } from '#lib/ui';
	import type { RoomStore } from '#lib/room/room.svelte.ts';
	import ReactionPicker from './ReactionPicker.svelte';

	type Props = { store: RoomStore; value: string; class?: string };
	let { store, value = $bindable(''), class: klass = '' }: Props = $props();

	let ref = $state<HTMLTextAreaElement | null>(null);
	const reason = $derived(store.lockReason('chat'));
	const offline = $derived(store.connection !== 'open');

	function send() {
		if (reason || !value.trim()) return;
		if (store.sendChat(value)) value = '';
		ref?.focus();
	}
</script>

<form
	class={['flex items-end gap-2', klass]}
	onsubmit={(e) => {
		e.preventDefault();
		send();
	}}
>
	<Textarea
		bind:ref
		bind:value
		rows={1}
		autosize
		maxlength={2000}
		disabled={!!reason}
		placeholder={reason ?? 'Message…'}
		aria-label="Message"
		enterkeyhint="send"
		class="min-h-11 py-2.5 sm:min-h-10 sm:py-2"
		onkeydown={(e) => {
			if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
				e.preventDefault();
				send();
			}
		}}
	/>
	<ReactionPicker {store} />
	<Button
		type="submit"
		variant="primary"
		icon={SendHorizontal}
		aria-label="Send message"
		disabledReason={reason ?? (offline ? 'Not connected' : null)}
		disabled={!value.trim()}
	/>
</form>
