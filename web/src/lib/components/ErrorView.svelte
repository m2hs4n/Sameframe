<script lang="ts">
	import { site } from '#lib/site.svelte.ts';
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';
	import CloudOff from '@lucide/svelte/icons/cloud-off';
	import Lock from '@lucide/svelte/icons/lock';
	import RotateCw from '@lucide/svelte/icons/rotate-cw';
	import SearchX from '@lucide/svelte/icons/search-x';
	import { session } from '#lib/session.svelte.ts';
	import { Button } from '#lib/ui';

	type Props = { status: number; message?: string | null };
	let { status, message }: Props = $props();

	const Icon = $derived(status === 404 ? SearchX : status === 403 ? Lock : CloudOff);
	const title = $derived(
		status === 404
			? 'This page doesn’t exist.'
			: status === 403
				? 'You don’t have access to this page.'
				: status === 503
					? `Can’t reach ${site.name}.`
					: 'Something went wrong.'
	);
	const text = $derived(
		status === 404
			? 'The link may be broken, or the page may have been removed.'
			: message || 'Please try again.'
	);
</script>

<svelte:head><title>{site.title(title)}</title></svelte:head>

<div class="flex flex-col items-center gap-6 text-center">
	<div class="flex size-14 items-center justify-center rounded-full bg-surface-2 text-muted">
		<Icon size={26} strokeWidth={1.75} aria-hidden="true" />
	</div>
	<div class="flex max-w-md flex-col gap-2">
		<h1 class="text-xl font-semibold text-balance">{title}</h1>
		<p class="text-base text-muted">{text}</p>
	</div>
	<div class="flex flex-wrap justify-center gap-2">
		{#if status >= 500}
			<Button variant="primary" icon={RotateCw} onclick={() => location.reload()}>Try again</Button>
		{/if}
		{#if session.user?.guest}
			<!-- A guest has one room and nothing else (PRODUCTION §3.3). -->
			{#if session.user.guestRoomId}
				<Button href="/room/{encodeURIComponent(session.user.guestRoomId)}" icon={ArrowLeft}>
					Back to your room
				</Button>
			{/if}
		{:else}
			<Button href="/" icon={ArrowLeft}>Back to rooms</Button>
		{/if}
	</div>
</div>
