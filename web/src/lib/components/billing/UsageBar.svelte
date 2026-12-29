<script lang="ts">
	import { Progress } from '#lib/ui';
	import { formatUsage } from '#lib/billing/price.ts';

	/**
	 * One quota as a labelled bar: "Storage · 1.2 GB of 2 GB", "Rooms · 2 of 3".
	 * Amber from 90 %, red when full (nothing more can be added).
	 */
	type Props = {
		label: string;
		used: number;
		total: number;
		/** `bytes` → "1.2 GB of 2 GB"; `count` → "2 of 3" */
		unit?: 'bytes' | 'count';
		class?: string;
	};

	let { label, used, total, unit = 'count', class: klass = '' }: Props = $props();

	const fraction = $derived(total > 0 ? used / total : used > 0 ? 1 : 0);
	const tone = $derived(fraction >= 1 ? 'danger' : fraction >= 0.9 ? 'warn' : 'accent');
	const text = $derived(unit === 'bytes' ? formatUsage(used, total) : `${used} of ${total}`);
</script>

<div class={['flex flex-col gap-1.5', klass]}>
	<div class="flex items-baseline justify-between gap-3 text-sm">
		<span class="font-medium text-text">{label}</span>
		<span class={['tabular', fraction >= 1 ? 'text-danger' : 'text-muted']}>{text}</span>
	</div>
	<Progress value={Math.min(1, fraction)} {tone} size="md" label="{label}: {text}" />
</div>
