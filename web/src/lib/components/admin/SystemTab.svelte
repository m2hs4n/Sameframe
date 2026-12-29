<script lang="ts">
	import { admin, errorMessage, type AdminStats } from '#lib/api';
	import { formatBytes } from '#lib/format.ts';
	import { formatMoney } from '#lib/billing/price.ts';
	import { Card, ErrorState, Skeleton } from '#lib/ui';
	import { productName, site } from '#lib/site.svelte.ts';
	import type { Snippet } from 'svelte';

	type Props = {
		/** Production mode puts the setup checklist above; it gets the stats once they are here. */
		top?: Snippet<[AdminStats | null]>;
		production?: boolean;
		/** The stats arrived (the page reads the pending orders from them). */
		onstats?: (stats: AdminStats) => void;
	};
	let { top, production = false, onstats }: Props = $props();

	let stats = $state<AdminStats | null>(null);
	let loadError = $state<string | null>(null);

	async function load() {
		loadError = null;
		try {
			const s = await admin.stats();
			stats = s;
			onstats?.(s);
		} catch (e) {
			loadError = errorMessage(e);
		}
	}
	$effect(() => {
		void load();
	});

	const disk = $derived.by(() => {
		if (!stats || stats.diskTotalBytes <= 0) return null;
		const total = stats.diskTotalBytes;
		const used = Math.max(0, total - stats.diskFreeBytes);
		const library = Math.min(stats.libraryBytes, used);
		const other = Math.max(0, used - library);
		const pct = (n: number) => `${(n / total) * 100}%`;
		return {
			total,
			library,
			other,
			free: stats.diskFreeBytes,
			pct,
			lowSpace: stats.diskFreeBytes / total < 0.1
		};
	});
</script>

{#if top && !loadError}<div class="mb-4">{@render top(stats)}</div>{/if}
{#if loadError}
	<ErrorState title="Couldn’t load server status" message={loadError} onRetry={load} />
{:else if !stats}
	<div class="grid gap-4" aria-busy="true" aria-label="Loading server status">
		<Card>
			<Skeleton class="h-4 w-24" /><Skeleton class="mt-4 h-2.5 w-full" rounded="full" /><Skeleton
				class="mt-4 h-4 w-48"
			/>
		</Card>
		<div class="grid grid-cols-3 gap-4">
			{#each [0, 1, 2] as i (i)}<Card>
					<Skeleton class="h-7 w-12" /><Skeleton class="mt-2 h-4 w-16" />
				</Card>{/each}
		</div>
	</div>
{:else}
	<div class="grid gap-4 lg:grid-cols-3">
		{#if production}
			<div class="grid grid-cols-3 gap-3 sm:gap-4 lg:col-span-3">
				{#each [['Subscribers', stats.subscribers], ['Pending orders', stats.pendingOrders], ['Guests', stats.guests]] as [label, n] (label)}
					{@render figure(String(label), Number(n ?? 0))}
				{/each}
			</div>
			<Card class="lg:col-span-3">
				<h2 class="text-md font-semibold">Revenue</h2>
				{#if stats.revenue?.length}
					<table class="mt-3 w-full text-left text-base sm:max-w-lg">
						<thead class="border-b border-line text-sm text-muted">
							<tr>
								<th scope="col" class="py-2 font-medium">Currency</th>
								<th scope="col" class="py-2 text-right font-medium">Last 30 days</th>
								<th scope="col" class="py-2 text-right font-medium">In total</th>
							</tr>
						</thead>
						<tbody class="divide-y divide-line">
							{#each stats.revenue as r (r.currency)}
								<tr>
									<th scope="row" class="py-2 font-normal text-muted">{r.currency}</th>
									<td class="py-2 text-right font-medium tabular">
										{formatMoney(r.last30Minor, r.currency)}
									</td>
									<td class="py-2 text-right tabular">{formatMoney(r.totalMinor, r.currency)}</td>
								</tr>
							{/each}
						</tbody>
					</table>
				{:else}
					<p class="mt-2 text-sm text-muted">No paid orders yet.</p>
				{/if}
			</Card>
		{/if}
		<Card class="lg:col-span-2">
			<h2 class="text-md font-semibold">Storage</h2>
			{#if disk}
				<div
					class="mt-4 flex h-2.5 w-full overflow-hidden rounded-full bg-surface-3"
					role="img"
					aria-label="Library {formatBytes(disk.library)}, other files {formatBytes(
						disk.other
					)}, free {formatBytes(disk.free)} of {formatBytes(disk.total)}"
				>
					<div class="h-full bg-accent" style:width={disk.pct(disk.library)}></div>
					<div class="h-full bg-faint/60" style:width={disk.pct(disk.other)}></div>
				</div>
				<dl class="mt-4 grid grid-cols-1 gap-3 text-sm sm:grid-cols-3">
					<div class="flex items-center gap-2">
						<span class="size-2.5 rounded-full bg-accent" aria-hidden="true"></span>
						<dt class="text-muted">Library</dt>
						<dd class="ml-auto font-medium tabular sm:ml-0">{formatBytes(disk.library)}</dd>
					</div>
					<div class="flex items-center gap-2">
						<span class="size-2.5 rounded-full bg-faint/60" aria-hidden="true"></span>
						<dt class="text-muted">Other</dt>
						<dd class="ml-auto font-medium tabular sm:ml-0">{formatBytes(disk.other)}</dd>
					</div>
					<div class="flex items-center gap-2">
						<span class="size-2.5 rounded-full bg-surface-3 ring-1 ring-line" aria-hidden="true"
						></span>
						<dt class="text-muted">Free</dt>
						<dd class={['ml-auto font-medium tabular sm:ml-0', disk.lowSpace && 'text-warn']}>
							{formatBytes(disk.free)}
						</dd>
					</div>
				</dl>
				<p class={['mt-3 text-sm', disk.lowSpace ? 'text-warn' : 'text-muted']}>
					{formatBytes(disk.free)} free of {formatBytes(disk.total)}{disk.lowSpace
						? ' — running low on space.'
						: '.'}
				</p>
			{:else}
				<p class="mt-2 text-sm text-muted">
					Disk size unknown. Library: {formatBytes(stats.libraryBytes)}.
				</p>
			{/if}
		</Card>

		<Card>
			<h2 class="text-md font-semibold">Versions</h2>
			<dl class="mt-3 flex flex-col divide-y divide-line text-sm">
				{#each [[productName(site.info.edition), stats.version], ['ffmpeg', stats.ffmpegVersion], ['yt-dlp', stats.ytdlpVersion]] as [name, v] (name)}
					<div class="flex items-center justify-between gap-3 py-2">
						<dt class="text-muted">{name}</dt>
						<dd class="truncate font-mono text-text">{v || 'not found'}</dd>
					</div>
				{/each}
			</dl>
		</Card>

		<div class="grid grid-cols-3 gap-3 sm:gap-4 lg:col-span-3">
			{#each [['Users', stats.users], ['Rooms', stats.rooms], ['Files', stats.files]] as [label, n] (label)}
				{@render figure(String(label), Number(n))}
			{/each}
		</div>
	</div>
{/if}

{#snippet figure(label: string, n: number)}
	<Card padding="sm" class="sm:p-5">
		<p class="text-xl font-semibold tabular sm:text-2xl">{n.toLocaleString()}</p>
		<p class="text-sm text-muted">{label}</p>
	</Card>
{/snippet}
