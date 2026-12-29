<script lang="ts">
	import type { LayoutProps } from './$types';
	let { data, children }: LayoutProps = $props();
</script>

{#if data.Frame}
	<data.Frame>
		{@render children()}
	</data.Frame>
{:else}
	{@render children()}
{/if}
