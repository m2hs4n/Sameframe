<script lang="ts">
	import type { Account } from '#lib/api';
	import { formatDate, timeLeft } from '#lib/billing/price.ts';
	import { isSubscriptionActive, limitLines } from '#lib/billing/plans.ts';
	import { Badge } from '#lib/ui';
	import UsageBar from './UsageBar.svelte';

	/**
	 * "Your plan" (PRODUCTION §12.3): name, what it includes, when it ends, storage and rooms used.
	 */
	type Props = { account: Account; now?: number };
	let { account, now = Date.now() }: Props = $props();

	const sub = $derived(account.subscription);
	const active = $derived(isSubscriptionActive(sub, now));
	const limits = $derived(sub?.limits ?? null);
	const ends = $derived(
		!sub
			? ''
			: sub.expiresAt === null
				? 'Never ends'
				: active
					? `Ends on ${formatDate(sub.expiresAt)} (${timeLeft(sub.expiresAt, now)})`
					: `Ended on ${formatDate(sub.expiresAt)}`
	);
	const storageTotal = $derived(account.limits?.storageBytes ?? 0);
	const roomsTotal = $derived(account.limits?.maxRooms ?? 0);
</script>

<section
	aria-labelledby="current-title"
	class="rounded-card border border-line bg-surface p-5 sm:p-6"
>
	{#if sub}
		<div class="flex flex-wrap items-start justify-between gap-3">
			<div class="min-w-0">
				<p class="text-sm text-muted">Your plan</p>
				<h2 id="current-title" class="mt-0.5 text-lg font-semibold break-words">{sub.planName}</h2>
				<p class="mt-1 text-sm text-muted">{ends}</p>
			</div>
			<Badge tone={active ? 'ok' : 'warn'} size="md">{active ? 'Active' : 'Ended'}</Badge>
		</div>
		{#if limits}
			<ul class="mt-4 flex flex-wrap gap-2" aria-label="Included">
				{#each limitLines(limits) as line (line)}
					<li><Badge size="md">{line}</Badge></li>
				{/each}
			</ul>
		{/if}
		{#if active}
			<div class="mt-5 grid gap-5 border-t border-line pt-5 sm:grid-cols-2">
				{#if storageTotal > 0 || account.usage.storageBytes > 0}
					<UsageBar
						label="Storage"
						used={account.usage.storageBytes}
						total={storageTotal}
						unit="bytes"
					/>
				{:else}
					<div class="flex flex-col gap-1.5 text-sm">
						<span class="font-medium text-text">Storage</span>
						<span class="text-muted">Streaming only — no files of your own.</span>
					</div>
				{/if}
				<UsageBar label="Rooms" used={account.usage.rooms} total={roomsTotal} />
			</div>
		{:else}
			<p class="mt-4 border-t border-line pt-4 text-base text-muted">
				Your rooms are paused and your files are kept. Renew or choose a plan below to carry on.
			</p>
		{/if}
	{:else}
		<p class="text-sm text-muted">Your plan</p>
		<h2 id="current-title" class="mt-0.5 text-lg font-semibold">You are on no plan</h2>
		<p class="mt-1 text-base text-muted">
			Choose one below to make rooms and watch your own films. Joining rooms friends share with you
			works without a plan.
		</p>
	{/if}
</section>
