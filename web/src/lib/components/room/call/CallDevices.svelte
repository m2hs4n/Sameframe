<script lang="ts">
	/** Microphone / camera / speaker choice and the call volume (DESIGN §8.2 call bar ⋯ menu). */
	import Headphones from '@lucide/svelte/icons/headphones';
	import { Select, Slider, type SelectOption } from '#lib/ui';
	import type { CallStore } from '#lib/call/call.svelte.ts';
	import type { DeviceKind } from '#lib/call/prefs.ts';

	let { call }: { call: CallStore } = $props();

	const ROWS: { kind: DeviceKind; label: string }[] = [
		{ kind: 'mic', label: 'Microphone' },
		{ kind: 'camera', label: 'Camera' },
		{ kind: 'speaker', label: 'Speaker' }
	];

	const rows = $derived(ROWS.filter((r) => r.kind !== 'speaker' || call.canPickSpeaker));

	function options(kind: DeviceKind): SelectOption[] {
		return [
			{ value: '', label: 'Default' },
			...call.devices[kind].map((d) => ({ value: d.id, label: d.label }))
		];
	}
</script>

<div class="flex flex-col gap-3" data-testid="call-devices">
	{#each rows as r (r.kind)}
		<label class="flex flex-col gap-1">
			<span class="text-xs font-medium text-muted">{r.label}</span>
			<Select
				size="sm"
				options={options(r.kind)}
				value={call.chosen[r.kind] ?? ''}
				onchange={(e) =>
					call.selectDevice(r.kind, (e.currentTarget as HTMLSelectElement).value || null)}
			/>
		</label>
	{/each}
	<div class="flex flex-col gap-1">
		<span class="flex items-center justify-between text-xs font-medium text-muted">
			Call volume
			<span class="text-faint tabular">{Math.round(call.volume * 100)}%</span>
		</span>
		<Slider
			label="Call volume"
			size="sm"
			value={call.volume}
			min={0}
			max={1}
			step={0.01}
			valueText="{Math.round(call.volume * 100)}%"
			onValueChange={(v) => call.setVolume(v)}
		/>
		<span class="text-xs text-faint">The film has its own volume in the player.</span>
	</div>
	<p class="flex gap-2 rounded-control bg-surface-2 px-2.5 py-2 text-xs text-muted">
		<Headphones size={14} strokeWidth={1.75} class="mt-px shrink-0" aria-hidden="true" />
		Headphones keep the film out of everyone’s microphone.
	</p>
</div>
