<script lang="ts">
	import type { Snippet } from 'svelte';
	import AppShell from './AppShell.svelte';
	import UploadTray from '../library/UploadTray.svelte';

	/** Everything around a signed-in page: the shell and the upload tray that outlives pages. */
	let { children }: { children: Snippet } = $props();
</script>

<AppShell>
	{@render children()}
</AppShell>
<UploadTray />
