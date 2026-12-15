<script lang="ts">
	import { formatAbsolute, formatRelative } from '../format';
	import { clock } from './clock.svelte';
	import Tooltip from './Tooltip.svelte';

	type Props = {
		/** epoch ms */
		ts: number | null | undefined;
		/** Text when ts is null. */
		empty?: string;
		/** Prefix inside the tooltip trigger, e.g. "Expires ". */
		prefix?: string;
		class?: string;
	};

	let { ts, empty = 'never', prefix = '', class: klass = '' }: Props = $props();
	const text = $derived(ts == null ? empty : formatRelative(ts, clock.now));
</script>

<!-- Relative time ("3 min ago") with the absolute time in a tooltip; updates every minute. -->
{#if ts == null}
	<span class={klass}>{prefix}{empty}</span>
{:else}
	<Tooltip text={formatAbsolute(ts)}>
		{#snippet children(props)}
			<!-- Focusable so keyboard users can reach the absolute time in the tooltip. -->
			<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
			<time
				{...props}
				datetime={new Date(ts).toISOString()}
				tabindex="0"
				class={['rounded-sm', klass]}
			>
				{prefix}{text}
			</time>
		{/snippet}
	</Tooltip>
{/if}
