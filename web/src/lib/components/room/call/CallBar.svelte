<script lang="ts">
	/**
	 * The call bar (DESIGN §8.2). Before joining: microphone / camera toggles saying how you will
	 * enter (mic on, camera off by default) and **Join call**. In the call: microphone, camera,
	 * ⋯ (devices, call volume) and a red leave button. `compact` is the phone's pill.
	 */
	import ChevronDown from '@lucide/svelte/icons/chevron-down';
	import ChevronUp from '@lucide/svelte/icons/chevron-up';
	import Ellipsis from '@lucide/svelte/icons/ellipsis';
	import Phone from '@lucide/svelte/icons/phone';
	import PhoneOff from '@lucide/svelte/icons/phone-off';
	import { Button, Popover } from '#lib/ui';
	import { CALL_ERROR_TEXT } from '#lib/call/media.ts';
	import type { RoomStore } from '#lib/room/room.svelte.ts';
	import CallDevices from './CallDevices.svelte';
	import CallToggle from './CallToggle.svelte';

	type Props = {
		store: RoomStore;
		compact?: boolean;
		collapsed?: boolean;
		onCollapse?: () => void;
	};
	let { store, compact = false, collapsed = false, onCollapse }: Props = $props();

	const call = $derived(store.call);
	const preJoin = $derived(call.phase === 'idle' || call.phase === 'asking');
	const joinReason = $derived(
		!call.supported
			? CALL_ERROR_TEXT.insecure
			: (store.lockReason('call') ??
					(call.full ? `The call is full (${call.max} people).` : null) ??
					(store.connection !== 'open' ? 'Not connected' : null))
	);
	let devicesOpen = $state(false);
</script>

<div
	class={['flex items-center', compact ? 'gap-1' : 'gap-1.5']}
	data-testid="call-bar"
	data-phase={call.phase}
>
	{#if call.supported && store.callsAvailable}
		{#if preJoin}
			<CallToggle
				kind="mic"
				preJoin
				round={compact}
				on={call.joinWith.audio}
				onclick={() => call.setJoinWith({ audio: !call.joinWith.audio })}
			/>
			<CallToggle
				kind="camera"
				preJoin
				round={compact}
				on={call.joinWith.video}
				onclick={() => call.setJoinWith({ video: !call.joinWith.video })}
			/>
			<Button
				variant="primary"
				icon={Phone}
				class={compact ? 'h-[44px]! rounded-full px-3.5' : 'flex-1'}
				loading={call.phase === 'asking'}
				disabledReason={joinReason}
				onclick={() => void call.join()}
				data-testid="join-call"
			>
				{compact ? 'Join' : 'Join call'}
			</Button>
		{:else}
			<CallToggle
				kind="mic"
				round={compact}
				on={call.wanted.mic}
				busy={call.pending.mic}
				onclick={() => call.toggleMic()}
			/>
			<CallToggle
				kind="camera"
				round={compact}
				on={call.wanted.camera}
				busy={call.pending.camera}
				onclick={() => call.toggleCamera()}
			/>
			<Popover
				bind:open={devicesOpen}
				label="Call settings"
				side="bottom"
				align="start"
				sheet={compact}
				onOpenChange={(o) => o && call.refreshDevices()}
			>
				{#snippet trigger(props)}
					<Button
						{...props}
						variant="ghost"
						icon={Ellipsis}
						aria-label="Call settings"
						tooltip={compact ? null : 'Devices and call volume'}
						class={compact ? 'size-[44px]! rounded-full' : ''}
					/>
				{/snippet}
				<CallDevices {call} />
			</Popover>
			{#if !compact}
				<span class="min-w-0 flex-1 truncate text-sm text-muted" data-testid="call-count">
					{call.count}
					{call.count === 1 ? 'person' : 'people'} in the call
				</span>
			{/if}
			<Button
				variant="danger"
				icon={PhoneOff}
				aria-label="Leave call"
				tooltip={compact ? null : 'Leave call'}
				class={compact ? 'size-[44px]! rounded-full' : ''}
				onclick={() => call.leave()}
				data-testid="leave-call"
			/>
		{/if}
	{:else if !compact}
		<span class="flex-1"></span>
	{/if}
	{#if onCollapse}
		<Button
			variant="ghost"
			size="sm"
			icon={collapsed ? ChevronDown : ChevronUp}
			aria-label={collapsed ? 'Show people' : 'Collapse people'}
			tooltip={collapsed ? 'Show people' : 'Collapse people'}
			aria-expanded={!collapsed}
			onclick={onCollapse}
		/>
	{/if}
</div>
