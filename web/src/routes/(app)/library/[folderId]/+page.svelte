<script lang="ts">
	import { page } from '$app/state';
	import LibraryView from '#lib/components/library/LibraryView.svelte';

	const folderId = $derived(page.params.folderId ?? null);
</script>

<LibraryView {folderId} />
