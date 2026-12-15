<script lang="ts">
	import CircleAlert from '@lucide/svelte/icons/circle-alert';
	import TriangleAlert from '@lucide/svelte/icons/triangle-alert';
	import type { LibraryFile } from '#lib/api';
	import { Badge, Tooltip } from '#lib/ui';

	/** `Processing…` (shimmer) · `Needs conversion` (warn) · `Failed` (danger, reason in tooltip). */
	let { file, class: klass = '' }: { file: LibraryFile; class?: string } = $props();
</script>

{#if file.status === 'processing'}
	<Badge tone="accent" shimmer class={klass}>Processing…</Badge>
{:else if file.status === 'failed'}
	<Tooltip text={file.error ?? 'Processing failed.'}>
		{#snippet children(props)}
			<!-- Focusable so the reason is reachable without a mouse. -->
			<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
			<span {...props} tabindex="0" class={['inline-flex rounded-full', klass]}>
				<Badge tone="danger" icon={CircleAlert}>Failed</Badge>
				<span class="sr-only">: {file.error ?? 'Processing failed.'}</span>
			</span>
		{/snippet}
	</Tooltip>
{:else if file.compat === 'transcode'}
	<!-- A failed conversion leaves the file ready with its original bytes and an error. -->
	<Tooltip text={file.error ?? 'May not play in browsers until it’s converted.'}>
		{#snippet children(props)}
			<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
			<span {...props} tabindex="0" class={['inline-flex rounded-full', klass]}>
				<Badge tone="warn" icon={TriangleAlert}>Needs conversion</Badge>
			</span>
		{/snippet}
	</Tooltip>
{/if}
