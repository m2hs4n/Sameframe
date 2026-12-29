<script lang="ts">
	import { site } from '#lib/site.svelte.ts';
	// The room (DESIGN §6): full-bleed, no app shell. Keyed by id (and a rejoin counter) so
	// switching rooms or rejoining after a kick starts from a clean store and socket.
	import { page } from '$app/state';
	import RoomView from '#lib/components/room/RoomView.svelte';

	let generation = $state(0);
	const id = $derived(page.params.id ?? '');
</script>

<svelte:head><title>{site.title('Room')}</title></svelte:head>

{#key `${id}:${generation}`}
	<RoomView {id} onRejoin={() => generation++} />
{/key}
