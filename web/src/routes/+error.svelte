<script lang="ts">
	import { page } from '$app/state';
	import ErrorView from '#lib/components/ErrorView.svelte';
	import Wordmark from '#lib/components/shell/Wordmark.svelte';
</script>

<main class="flex min-h-dvh flex-col items-center justify-center gap-8 px-6 py-12">
	<Wordmark />
	<ErrorView status={page.status} message={page.error?.message} />
</main>
