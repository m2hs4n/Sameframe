<script lang="ts">
	import type { LayoutProps } from './$types';
	import '../app.css';
	import { Tooltip } from 'bits-ui';
	import Toaster from '#lib/ui/Toaster.svelte';
	import '#lib/theme.svelte.ts';

	let { children }: LayoutProps = $props();
</script>

<Tooltip.Provider delayDuration={400} skipDelayDuration={200}>
	{@render children()}
</Tooltip.Provider>
<Toaster />
