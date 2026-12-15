<script lang="ts">
	// Errors inside the app area (403 on admin pages, 404s) keep the shell and its navigation.
	import { page } from '$app/state';
	import ErrorView from '#lib/components/ErrorView.svelte';
</script>

<div class="flex min-h-[50dvh] items-center justify-center py-12">
	<ErrorView status={page.status} message={page.error?.message} />
</div>
