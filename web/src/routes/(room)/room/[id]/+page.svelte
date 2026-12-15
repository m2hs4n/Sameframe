<script lang="ts">
	// PLACEHOLDER — the room agent implements DESIGN §6 here (full-bleed, no app shell).
	import { page } from '$app/state';
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';
	import Clapperboard from '@lucide/svelte/icons/clapperboard';
	import { Button, EmptyState } from '#lib/ui';
</script>

<svelte:head><title>Room · Matinee</title></svelte:head>

<main class="flex min-h-dvh items-center justify-center p-6">
	<EmptyState
		icon={Clapperboard}
		title="The room is coming soon."
		description="Room {page.params.id}"
	>
		<Button href="/" icon={ArrowLeft}>Back to rooms</Button>
	</EmptyState>
</main>
