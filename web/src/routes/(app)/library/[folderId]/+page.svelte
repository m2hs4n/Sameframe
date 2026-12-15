<script lang="ts">
	// PLACEHOLDER — the library agent implements DESIGN §5.4 here.
	import FolderOpen from '@lucide/svelte/icons/folder-open';
	import { EmptyState } from '#lib/ui';
	import PageHeader from '#lib/components/PageHeader.svelte';
</script>

<svelte:head><title>Library · Matinee</title></svelte:head>

<PageHeader title="Library" class="mb-6" />
<EmptyState icon={FolderOpen} title="The library is coming soon." />
