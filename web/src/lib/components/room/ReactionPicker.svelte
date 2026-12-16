<script lang="ts">
	/**
	 * The smiley button and its row of eight reactions (DESIGN §8.3), in the player's control
	 * bar and next to the chat field. Rendered in place (no portal) so it also works in full
	 * screen. Disabled with a reason without `chat`; a burst is held at the server's limit.
	 */
	import Smile from '@lucide/svelte/icons/smile';
	import { REACTIONS } from '#lib/api';
	import { Button } from '#lib/ui';
	import type { RoomStore } from '#lib/room/room.svelte.ts';

	type Props = {
		store: RoomStore;
		/** Over the picture (control bar). */
		onMedia?: boolean;
		onOpenChange?: (open: boolean) => void;
	};
	let { store, onMedia = false, onOpenChange }: Props = $props();

	let open = $state(false);
	let cooling = $state(false);
	let root = $state<HTMLDivElement | null>(null);
	const reason = $derived(store.lockReason('chat'));

	$effect(() => {
		if (reason) open = false;
	});
	$effect(() => {
		onOpenChange?.(open);
	});

	function pick(emoji: string) {
		if (store.react(emoji) || reason) return;
		cooling = true;
		setTimeout(() => (cooling = false), Math.max(200, store.reactionWait()));
	}

	function onWindowPointer(e: PointerEvent) {
		if (open && root && !root.contains(e.target as Node)) open = false;
	}
</script>

<svelte:window
	onpointerdown={onWindowPointer}
	onkeydown={(e) => {
		if (open && e.key === 'Escape') {
			e.stopPropagation();
			open = false;
		}
	}}
/>

<div class="relative" bind:this={root}>
	<Button
		variant={onMedia ? 'media' : 'ghost'}
		icon={Smile}
		aria-label="React"
		aria-expanded={open}
		tooltip={onMedia || open ? null : 'React'}
		disabledReason={reason}
		onclick={() => (open = !open)}
		data-testid="react-button"
	/>
	{#if open}
		<div
			role="toolbar"
			aria-label="Reactions"
			class={[
				'absolute right-0 bottom-full z-30 mb-2 grid w-max animate-pop-in grid-cols-4 gap-0.5 rounded-card border p-1 shadow-float sm:grid-cols-8 sm:rounded-full',
				onMedia ? 'border-white/15 bg-black/85' : 'border-line bg-surface'
			]}
			data-testid="reaction-row"
		>
			{#each REACTIONS as e (e)}
				<button
					type="button"
					class={[
						'inline-flex size-[44px] items-center justify-center rounded-full text-xl transition-transform duration-100 hover:scale-115 disabled:opacity-40 sm:size-9',
						onMedia ? 'hover:bg-white/15' : 'hover:bg-surface-2'
					]}
					aria-label="React with {e}"
					title={cooling ? 'Slow down a little' : undefined}
					disabled={cooling}
					onclick={() => pick(e)}
				>
					{e}
				</button>
			{/each}
		</div>
	{/if}
</div>
