<script lang="ts">
	/** Room name in the top bar; inline-editable for the owner (and admins). */
	import Pencil from '@lucide/svelte/icons/pencil';
	import { tick } from 'svelte';
	import { toast } from '#lib/ui';
	import type { RoomStore } from '#lib/room/room.svelte.ts';

	type Props = { store: RoomStore; class?: string };
	let { store, class: klass = '' }: Props = $props();

	let editing = $state(false);
	let draft = $state('');
	let input = $state<HTMLInputElement | null>(null);

	const name = $derived(store.room?.name ?? '');

	async function start() {
		draft = name;
		editing = true;
		await tick();
		input?.select();
	}

	function commit() {
		if (!editing) return;
		editing = false;
		const next = draft.trim();
		if (!next || next === name) return;
		if (next.length > 60) {
			toast.error('Room names can be at most 60 characters.');
			return;
		}
		store.updateRoom({ name: next });
	}
</script>

{#if editing}
	<input
		bind:this={input}
		bind:value={draft}
		maxlength={60}
		aria-label="Room name"
		class={[
			'h-9 w-full max-w-72 min-w-0 rounded-control border border-accent bg-surface-2 px-2 text-md font-semibold text-text outline-none focus-visible:ring-2 focus-visible:ring-accent/30',
			klass
		]}
		onblur={commit}
		onkeydown={(e) => {
			if (e.key === 'Enter') {
				e.preventDefault();
				commit();
			} else if (e.key === 'Escape') {
				e.preventDefault();
				editing = false;
			}
		}}
	/>
{:else if store.ownerLike && !store.demo}
	<button
		type="button"
		class={[
			'group inline-flex min-w-0 items-center gap-1.5 rounded-control px-1.5 py-1 text-left hover:bg-surface-2',
			klass
		]}
		onclick={start}
		title="Rename room"
	>
		<h1 class="truncate text-md font-semibold">{name}</h1>
		<Pencil
			size={14}
			strokeWidth={1.75}
			class="shrink-0 text-faint transition-colors group-hover:text-muted"
			aria-hidden="true"
		/>
		<span class="sr-only">Rename</span>
	</button>
{:else}
	<h1 class={['truncate px-1.5 text-md font-semibold', klass]}>{name}</h1>
{/if}
