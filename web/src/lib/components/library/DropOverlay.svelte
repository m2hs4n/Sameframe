<script lang="ts">
	import Ban from '@lucide/svelte/icons/ban';
	import Upload from '@lucide/svelte/icons/upload';

	/** Whole-page drop target: dashed accent overlay "Drop to upload to *Folder*". */
	type Props = {
		visible: boolean;
		folderName: string;
		allowed: boolean;
		/** Why not, when `allowed` is false. */
		reason?: string | null;
	};
	let { visible, folderName, allowed, reason = null }: Props = $props();
</script>

{#if visible}
	<div
		class="pointer-events-none fixed inset-0 z-50 flex animate-fade-in items-center justify-center bg-scrim p-4 backdrop-blur-[2px] sm:p-6"
		role="presentation"
	>
		<div
			class={[
				'flex size-full flex-col items-center justify-center gap-3 rounded-sheet border-2 border-dashed p-6 text-center',
				allowed ? 'border-accent bg-accent-soft' : 'border-danger/60 bg-danger/10'
			]}
		>
			<div
				class={[
					'flex size-16 items-center justify-center rounded-full',
					allowed ? 'bg-accent text-accent-ink' : 'bg-danger/20 text-danger'
				]}
			>
				{#if allowed}
					<Upload size={28} strokeWidth={1.75} aria-hidden="true" />
				{:else}
					<Ban size={28} strokeWidth={1.75} aria-hidden="true" />
				{/if}
			</div>
			{#if allowed}
				<p class="text-lg font-semibold text-text">
					Drop to upload to <em class="font-semibold text-accent">{folderName}</em>
				</p>
				<p class="text-base text-muted">Video and audio files. Several at once is fine.</p>
			{:else}
				<p class="text-lg font-semibold text-text">
					{reason ? 'Nothing can be added' : 'You can’t upload files'}
				</p>
				<p class="text-base text-muted">
					{reason ?? 'Ask an administrator for upload permission.'}
				</p>
			{/if}
		</div>
	</div>
{/if}
