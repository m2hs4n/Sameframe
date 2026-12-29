<script lang="ts">
	/** The library's storage line (PRODUCTION §12.3): a bar, or why nothing can be added. */
	import HardDrive from '@lucide/svelte/icons/hard-drive';
	import { Button } from '#lib/ui';
	import { formatBytes } from '#lib/format.ts';
	import { PLANS_HREF } from '#lib/plan-required.ts';
	import type { StorageState } from '#lib/billing/storage.ts';
	import UsageBar from '#lib/components/billing/UsageBar.svelte';

	let { storage: s }: { storage: StorageState } = $props();

	const TITLE = {
		streaming: 'Your plan is streaming only',
		'no-plan': 'Nothing can be added right now'
	};
</script>

{#if s.kind === 'ok'}
	<UsageBar label="Storage" used={s.used} total={s.total} unit="bytes" class="sm:max-w-sm" />
{:else if s.kind !== 'unlimited'}
	<section
		class="flex flex-col gap-3 rounded-card border border-line bg-surface p-4 sm:flex-row sm:items-center sm:gap-5"
		aria-label="Storage"
		data-testid="storage-notice"
	>
		{#if s.kind === 'full'}
			<div class="flex min-w-0 flex-1 flex-col gap-2">
				<UsageBar label="Storage" used={s.used} total={s.total} unit="bytes" class="sm:max-w-sm" />
				<p class="text-sm text-muted">{s.reason}</p>
			</div>
		{:else}
			<div class="flex min-w-0 flex-1 items-start gap-3">
				<HardDrive
					size={18}
					strokeWidth={1.75}
					class="mt-0.5 shrink-0 text-muted"
					aria-hidden="true"
				/>
				<div class="min-w-0">
					<p class="font-medium text-text">{TITLE[s.kind]}</p>
					<p class="text-sm text-muted">
						{s.kind === 'streaming'
							? 'Play links in your rooms. To keep your own files here, choose a plan with storage.'
							: s.reason}
						{#if s.used > 0}
							Your files ({formatBytes(s.used)}) stay here; you can delete them.
						{/if}
					</p>
				</div>
			</div>
		{/if}
		<Button href={PLANS_HREF} class="shrink-0">See plans</Button>
	</section>
{/if}
