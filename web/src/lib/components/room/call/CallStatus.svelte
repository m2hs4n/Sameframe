<script lang="ts">
	/** One line explaining the call's state (DESIGN §8.2 states), or nothing. */
	import CircleAlert from '@lucide/svelte/icons/circle-alert';
	import Lock from '@lucide/svelte/icons/lock';
	import ShieldAlert from '@lucide/svelte/icons/shield-alert';
	import X from '@lucide/svelte/icons/x';
	import type { LucideIcon } from '@lucide/svelte';
	import { Spinner } from '#lib/ui';
	import { CALL_ERROR_TEXT } from '#lib/call/media.ts';
	import type { RoomStore } from '#lib/room/room.svelte.ts';

	type Props = { store: RoomStore; class?: string };
	let { store, class: klass = '' }: Props = $props();

	const call = $derived(store.call);

	type Line = {
		text: string;
		tone: 'muted' | 'danger' | 'info';
		icon?: LucideIcon;
		busy?: boolean;
		dismiss?: boolean;
		id: string;
	};

	const line = $derived.by((): Line | null => {
		if (!call.supported)
			return { text: CALL_ERROR_TEXT.insecure, tone: 'info', icon: ShieldAlert, id: 'insecure' };
		switch (call.phase) {
			case 'asking': {
				const { audio, video } = call.joinWith;
				const what = audio && video ? 'microphone and camera' : video ? 'camera' : 'microphone';
				return {
					text: `Allow ${what} access in your browser.`,
					tone: 'info',
					busy: true,
					id: 'asking'
				};
			}
			case 'joining':
				return { text: 'Joining the call…', tone: 'muted', busy: true, id: 'joining' };
			case 'reconnecting':
				return { text: 'Reconnecting to call…', tone: 'muted', busy: true, id: 'reconnecting' };
		}
		if (!call.active && store.lockReason('call'))
			return { text: CALL_ERROR_TEXT.forbidden, tone: 'muted', icon: Lock, id: 'forbidden' };
		if (call.error && call.error !== 'forbidden') {
			const text =
				call.error === 'full'
					? `The call is full (${call.max} people).`
					: CALL_ERROR_TEXT[call.error];
			return { text, tone: 'danger', icon: CircleAlert, dismiss: true, id: call.error };
		}
		return null;
	});
</script>

{#if line}
	<p
		class={[
			'flex items-start gap-1.5 text-sm',
			line.tone === 'danger' ? 'text-danger' : line.tone === 'info' ? 'text-text' : 'text-muted',
			klass
		]}
		role={line.tone === 'danger' ? 'alert' : 'status'}
		data-testid="call-status"
		data-state={line.id}
	>
		{#if line.busy}
			<span class="mt-px shrink-0"><Spinner size={14} /></span>
		{:else if line.icon}
			<line.icon size={15} strokeWidth={1.75} class="mt-px shrink-0" aria-hidden="true" />
		{/if}
		<span class="flex-1">{line.text}</span>
		{#if line.dismiss}
			<button
				type="button"
				class="-m-1 shrink-0 rounded-control p-1 text-muted hover:bg-surface-2 hover:text-text"
				aria-label="Dismiss"
				onclick={() => call.clearError()}
			>
				<X size={14} strokeWidth={2} aria-hidden="true" />
			</button>
		{/if}
	</p>
{/if}
