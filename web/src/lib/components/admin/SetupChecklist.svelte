<script lang="ts">
	/** What is still missing before the site can sell (PRODUCTION §12.5). */
	import ArrowRight from '@lucide/svelte/icons/arrow-right';
	import CircleCheck from '@lucide/svelte/icons/circle-check';
	import Circle from '@lucide/svelte/icons/circle';
	import { admin, errorMessage, type SiteSettings } from '#lib/api';
	import { Button, Card, ErrorState, Skeleton } from '#lib/ui';
	import { setupChecklist, type AdminTab, type SiteGroup } from '#lib/admin/checklist.ts';
	import { site } from '#lib/site.svelte.ts';

	type Props = {
		/** From `/admin/stats`; null while it loads. */
		publicUrl: boolean | null;
		onopen: (tab: AdminTab, group?: SiteGroup) => void;
	};
	let { publicUrl, onopen }: Props = $props();

	let settings = $state<SiteSettings | null>(null);
	let loadError = $state<string | null>(null);
	async function load() {
		loadError = null;
		try {
			settings = await admin.getSiteSettings();
		} catch (e) {
			loadError = errorMessage(e);
		}
	}
	$effect(() => {
		void load();
	});

	const items = $derived(
		settings && publicUrl !== null ? setupChecklist({ site: site.info, settings, publicUrl }) : []
	);
	const done = $derived(items.filter((i) => i.done).length);
</script>

<Card>
	<div class="flex items-baseline justify-between gap-3">
		<h2 class="text-md font-semibold">Setup</h2>
		{#if items.length}
			<span class="text-sm text-muted tabular">{done} of {items.length} done</span>
		{/if}
	</div>
	{#if loadError}
		<ErrorState compact title="Couldn’t check the setup" message={loadError} onRetry={load} />
	{:else if !items.length}
		<div class="mt-4 flex flex-col gap-4" aria-busy="true" aria-label="Checking the setup">
			{#each [0, 1, 2, 3, 4] as i (i)}<Skeleton class="h-4 w-64" />{/each}
		</div>
	{:else}
		<ul class="mt-2 divide-y divide-line">
			{#each items as i (i.key)}
				<li class="flex min-h-12 items-center gap-3 py-2.5" data-done={i.done}>
					{#if i.done}
						<CircleCheck size={18} class="shrink-0 text-ok" aria-hidden="true" />
					{:else}
						<Circle size={18} class="shrink-0 text-faint" aria-hidden="true" />
					{/if}
					<div class="min-w-0 flex-1">
						<p class={i.done ? 'text-muted' : 'font-medium'}>
							{i.label}
							<span class="sr-only">{i.done ? '(done)' : '(to do)'}</span>
						</p>
						{#if !i.done}<p class="text-sm text-muted">{i.hint}</p>{/if}
					</div>
					{#if i.fix}
						{@const fix = i.fix}
						<Button
							size="sm"
							variant="ghost"
							iconRight={ArrowRight}
							aria-label="{i.done ? 'Open' : 'Set up'}: {i.label}"
							onclick={() => onopen(fix.tab, fix.group)}
						>
							{i.done ? 'Open' : 'Set up'}
						</Button>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}
</Card>
