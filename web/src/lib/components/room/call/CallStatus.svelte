<script lang="ts">
	/** One line explaining the call's state (DESIGN §8.2 states), or nothing. */
	import CircleAlert from '@lucide/svelte/icons/circle-alert';
	import Lock from '@lucide/svelte/icons/lock';
	import ShieldAlert from '@lucide/svelte/icons/shield-alert';
	import Volume2 from '@lucide/svelte/icons/volume-2';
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
		/** The line is a button (e.g. a gesture the browser needs). */
		action?: () => void;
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
		if (call.inCall && call.audioBlocked)
			return {
				text: 'Tap to hear the call',
				tone: 'info',
				icon: Volume2,
				action: () => call.resumeAudio(),
				id: 'audio-blocked'
			};
		if (!call.active && store.lockReason('call'))
			return { text: CALL_ERROR_TEXT.forbidden, tone: 'muted', icon: Lock, id: 'forbidden' };
		if (call.error && call.error !== 'forbidden') {
			const text =
				call.error === 'full'
					? `The call is full (${call.max} people).`
					: (call.errorDetail ?? CALL_ERROR_TEXT[call.error]);
			return { text, tone: 'danger', icon: CircleAlert, dismiss: true, id: call.error };
		}
		return null;
	});
</script>

{#if line?.action}
	<button
		type="button"
		class={[
			'flex w-full items-center gap-1.5 rounded-control border border-accent/40 bg-accent/10 px-2.5 py-2 text-left text-sm font-medium text-text hover:bg-accent/15',
			klass
		]}
		data-testid="call-status"
		data-state={line.id}
		onclick={line.action}
	>
		{#if line.icon}
			<line.icon size={15} strokeWidth={1.75} class="shrink-0" aria-hidden="true" />
		{/if}
		<span class="flex-1">{line.text}</span>
	</button>
{:else if line}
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
