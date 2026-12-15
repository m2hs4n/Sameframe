<script lang="ts">
	import type { LayoutProps } from './$types';
	import AppShell from '#lib/components/shell/AppShell.svelte';
	import UploadTray from '#lib/components/library/UploadTray.svelte';
	let { children }: LayoutProps = $props();
</script>

<AppShell>
	{@render children()}
</AppShell>
<UploadTray />
