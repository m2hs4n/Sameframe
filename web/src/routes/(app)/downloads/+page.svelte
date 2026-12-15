<script lang="ts">
	// PLACEHOLDER — the downloads agent implements DESIGN §5.5 here.
	import CloudDownload from '@lucide/svelte/icons/cloud-download';
	import { EmptyState } from '#lib/ui';
	import PageHeader from '#lib/components/PageHeader.svelte';
</script>

<svelte:head><title>Downloads · Matinee</title></svelte:head>

<PageHeader title="Downloads" class="mb-6" />
<EmptyState icon={CloudDownload} title="Downloads are coming soon." />
