<script lang="ts">
	/**
	 * What "Invite" opens for the owner when public links can be used here (PRODUCTION §12.4): the
	 * room link for people with an account, then the public link with its switch, copy and reset.
	 */
	import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
	import { errorMessage, isApiError, rooms as roomsApi } from '#lib/api';
	import { Button, CopyField, Switch, toast } from '#lib/ui';
	import { isPlanRequired, PLANS_HREF } from '#lib/plan-required.ts';
	import type { RoomStore } from '#lib/room/room.svelte.ts';
	import type { PublicLinkInput, PublicLinkState } from '#lib/room/share.ts';

	type Props = {
		store: RoomStore;
		link: Extract<PublicLinkState, { shown: true }>;
		denied: PublicLinkInput['denied'];
		onReset: () => void;
	};
	let { store, link, denied = $bindable(null), onReset }: Props = $props();

	let busy = $state(false);
	const roomUrl = $derived(`${location.origin}/room/${encodeURIComponent(store.id)}`);

	// REST only: the socket refuses `guestAccess` because switching it off removes people.
	async function toggle(on: boolean) {
		if (busy) return;
		busy = true;
		denied = null;
		try {
			store.setInfo(await roomsApi.updateRoom(store.id, { settings: { guestAccess: on } }));
			toast.success(on ? 'Public link is on' : 'Public link is off');
		} catch (e) {
			if (on && (isPlanRequired(e) || (isApiError(e) && e.status === 403))) {
				denied = { plan: isPlanRequired(e), message: errorMessage(e) };
			} else {
				toast.error(errorMessage(e));
			}
		} finally {
			busy = false;
		}
	}
</script>

<div class="flex flex-col gap-4 p-1" data-testid="invite-panel">
	<div class="flex flex-col gap-1.5">
		<h2 class="text-sm font-medium text-text">Room link</h2>
		<CopyField value={roomUrl} label="Room link" copiedMessage="Link copied" />
		<p class="text-sm text-muted">For people who have an account here.</p>
	</div>

	<div class="flex flex-col gap-2 border-t border-line pt-3">
		<div class="flex min-h-10 items-start justify-between gap-4">
			<div class="min-w-0">
				<label for="public-link" class="text-sm font-medium text-text">Public link</label>
				<p class="text-sm text-muted">Anyone with it can join without an account.</p>
			</div>
			<!-- `checked` mirrors the server: a refused change must fall back. -->
			<Switch
				id="public-link"
				aria-label="Public link"
				bind:checked={() => link.on, (v) => void toggle(v)}
				disabled={busy || link.disabled}
			/>
		</div>
		{#if link.reason}
			<p class="text-sm text-warn" role="status" data-testid="public-link-reason">
				{link.reason}
				{#if link.seePlans}
					<a href={PLANS_HREF} class="font-medium text-info hover:underline">See plans</a>
				{/if}
			</p>
		{/if}
		{#if link.link}
			<CopyField
				value={location.origin + link.link}
				label="Public link"
				copiedMessage="Public link copied"
			/>
		{/if}
		{#if link.on}
			<div class="flex items-center justify-between gap-3">
				<p class="text-sm text-muted">Switching it off removes the guests who are here.</p>
				{#if link.link}
					<Button size="sm" variant="ghost" icon={RotateCcw} class="shrink-0" onclick={onReset}>
						Reset link
					</Button>
				{/if}
			</div>
		{/if}
	</div>
</div>
