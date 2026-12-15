<script lang="ts">
	import { goto } from '$app/navigation';
	import { Button, Modal } from '#lib/ui';
	import AddDownloadForm from './AddDownloadForm.svelte';

	/** The library toolbar's "Add from URL" (DESIGN §5.4 → §5.5), current folder preselected. */
	type Props = { open?: boolean; folderId: string | null; initialUrl?: string };
	let { open = $bindable(false), folderId, initialUrl = '' }: Props = $props();
</script>

<Modal
	bind:open
	title="Add from URL"
	description="The server downloads the video into the library. It must be a video."
	size="lg"
>
	{#if open}
		<AddDownloadForm
			{folderId}
			{initialUrl}
			autofocus
			oncreated={() => {
				open = false;
			}}
		>
			{#snippet secondary()}
				<Button variant="ghost" onclick={() => void goto('/downloads')}>View downloads</Button>
			{/snippet}
		</AddDownloadForm>
	{/if}
</Modal>
