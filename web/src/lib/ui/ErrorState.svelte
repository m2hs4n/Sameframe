<script lang="ts">
	import CloudOff from '@lucide/svelte/icons/cloud-off';
	import RotateCw from '@lucide/svelte/icons/rotate-cw';
	import Button from './Button.svelte';

	type Props = {
		/** What happened, in plain words (server messages are shown as is). */
		message: string;
		title?: string;
		onRetry?: () => unknown;
		compact?: boolean;
		class?: string;
	};

	let {
		message,
		title = 'Couldn’t load this',
		onRetry,
		compact = false,
		class: klass = ''
	}: Props = $props();
	let busy = $state(false);

	async function retry() {
		busy = true;
		try {
			await onRetry?.();
		} finally {
			busy = false;
		}
	}
</script>

<div
	role="alert"
	class={[
		'flex flex-col items-center justify-center gap-2 text-center',
		compact ? 'px-4 py-6' : 'rounded-card border border-line bg-surface px-6 py-10',
		klass
	]}
>
	<CloudOff size={22} strokeWidth={1.75} class="text-danger" aria-hidden="true" />
	<p class="text-md font-medium text-text">{title}</p>
	<p class="max-w-sm text-base text-muted">{message}</p>
	{#if onRetry}
		<Button class="mt-2" size="sm" icon={RotateCw} loading={busy} onclick={retry}>Retry</Button>
	{/if}
</div>
