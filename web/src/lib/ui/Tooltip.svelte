<script lang="ts" module>
	export type TooltipTriggerProps = Record<string, unknown>;
</script>

<script lang="ts">
	import { Tooltip } from 'bits-ui';
	import { portalTarget } from './layer.svelte';
	import type { Snippet } from 'svelte';

	type Props = {
		/** Tooltip text. Empty/undefined renders the trigger without a tooltip. */
		text?: string | null;
		/** Rich content instead of `text`. */
		content?: Snippet;
		side?: 'top' | 'bottom' | 'left' | 'right';
		delay?: number;
		/**
		 * The trigger. Spread the given props onto ONE focusable element:
		 * `{#snippet children(props)}<button {...props}>…</button>{/snippet}`
		 */
		children: Snippet<[TooltipTriggerProps]>;
	};

	let { text, content, side = 'top', delay, children }: Props = $props();
</script>

{#if text || content}
	<Tooltip.Root delayDuration={delay}>
		<Tooltip.Trigger>
			{#snippet child({ props })}
				{@render children(props)}
			{/snippet}
		</Tooltip.Trigger>
		<Tooltip.Portal to={portalTarget()}>
			<Tooltip.Content
				{side}
				sideOffset={6}
				collisionPadding={8}
				class="z-50 max-w-72 rounded-control border border-line bg-surface-3 px-2.5 py-1.5 text-sm text-text shadow-float data-[state=closed]:animate-fade-out data-[state=delayed-open]:animate-fade-in data-[state=instant-open]:animate-fade-in"
			>
				{#if content}{@render content()}{:else}{text}{/if}
			</Tooltip.Content>
		</Tooltip.Portal>
	</Tooltip.Root>
{:else}
	{@render children({})}
{/if}
