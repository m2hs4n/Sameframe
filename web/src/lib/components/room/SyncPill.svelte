<script lang="ts">
	/**
	 * Sync pill (DESIGN §6.1): `In sync · 38 ms` / `Syncing…` / `Reconnecting…`, with latency,
	 * clock offset and drift in a tooltip. `compact` shows only the dot (phone top bar).
	 */
	import { Tooltip } from '#lib/ui';
	import type { RoomStore } from '#lib/room/room.svelte.ts';

	type Props = { store: RoomStore; compact?: boolean };
	let { store, compact = false }: Props = $props();

	const SYNCING_AFTER_MS = 1000;

	// Only call it "Syncing…" when a correction lasts; brief nudges stay "In sync".
	let correctingSince = $state<number | null>(null);
	let syncing = $state(false);
	$effect(() => {
		const s = store.sync.state;
		const correcting = s === 'correcting' || s === 'buffering';
		if (!correcting) {
			correctingSince = null;
			syncing = false;
			return;
		}
		correctingSince ??= Date.now();
		const wait = SYNCING_AFTER_MS - (Date.now() - correctingSince);
		if (wait <= 0) {
			syncing = true;
			return;
		}
		const t = setTimeout(() => (syncing = true), wait);
		return () => clearTimeout(t);
	});

	const down = $derived(store.connection === 'reconnecting' || store.connection === 'connecting');
	const latency = $derived(store.latency == null ? null : Math.round(store.latency));
	const tone = $derived(down ? 'danger' : syncing ? 'warn' : 'ok');
	const label = $derived(
		down
			? 'Reconnecting…'
			: syncing
				? 'Syncing…'
				: latency != null
					? `In sync · ${latency} ms`
					: 'In sync'
	);

	// Offset of the server clock vs this device's wall clock (informational).
	const wallOffset = $derived(Math.round(store.offset + performance.now() - Date.now()));
	const drift = $derived(store.sync.drift);
	const fmtMs = (n: number) => `${n > 0 ? '+' : ''}${n} ms`;
</script>

<Tooltip side="bottom">
	{#snippet content()}
		<dl class="grid grid-cols-[auto_auto] gap-x-4 gap-y-0.5 text-sm">
			<dt class="text-muted">Latency</dt>
			<dd class="text-right tabular">{latency != null ? `${latency} ms` : '–'}</dd>
			<dt class="text-muted">Clock offset</dt>
			<dd class="text-right tabular">{fmtMs(wallOffset)}</dd>
			<dt class="text-muted">Drift</dt>
			<dd class="text-right tabular">
				{drift != null && store.media ? `${drift >= 0 ? '+' : ''}${drift.toFixed(2)} s` : '–'}
			</dd>
		</dl>
	{/snippet}
	{#snippet children(props)}
		<button
			{...props}
			type="button"
			data-testid="sync-pill"
			data-state={tone}
			aria-label={label}
			class={[
				'inline-flex shrink-0 items-center gap-1.5 rounded-full text-sm font-medium whitespace-nowrap tabular',
				compact ? 'size-9 justify-center' : 'h-7 px-2.5',
				!compact && tone === 'ok' && 'bg-ok/12 text-ok',
				!compact && tone === 'warn' && 'bg-warn/14 text-warn',
				!compact && tone === 'danger' && 'bg-danger/14 text-danger'
			]}
		>
			<span
				class={[
					'size-2 shrink-0 rounded-full',
					tone === 'ok' && 'bg-ok',
					tone === 'warn' && 'bg-warn',
					tone === 'danger' && 'animate-pulse-dot bg-danger'
				]}
				aria-hidden="true"
			></span>
			{#if !compact}{label}{/if}
		</button>
	{/snippet}
</Tooltip>
