<script lang="ts">
	type Props = {
		/** 0 … 1; null = indeterminate. */
		value: number | null;
		tone?: 'accent' | 'ok' | 'warn' | 'danger' | 'muted';
		size?: 'xs' | 'sm' | 'md';
		/** Accessible name, e.g. "Upload progress". */
		label: string;
		class?: string;
	};

	let { value, tone = 'accent', size = 'sm', label, class: klass = '' }: Props = $props();

	const pct = $derived(
		value == null ? null : Math.round(Math.min(1, Math.max(0, value)) * 1000) / 10
	);
	const fills = {
		accent: 'bg-accent',
		ok: 'bg-ok',
		warn: 'bg-warn',
		danger: 'bg-danger',
		muted: 'bg-faint'
	};
	const heights = { xs: 'h-0.5', sm: 'h-1', md: 'h-1.5' };
</script>

<div
	role="progressbar"
	aria-label={label}
	aria-valuemin={0}
	aria-valuemax={100}
	aria-valuenow={pct ?? undefined}
	class={['relative w-full overflow-hidden rounded-full bg-surface-3', heights[size], klass]}
>
	{#if pct == null}
		<div
			class={[
				'absolute inset-y-0 w-1/3 animate-[indeterminate_1.2s_ease-in-out_infinite] rounded-full',
				fills[tone]
			]}
		></div>
	{:else}
		<div
			class={['h-full rounded-full transition-[width] duration-200 ease-out', fills[tone]]}
			style:width="{pct}%"
		></div>
	{/if}
</div>

<style>
	@keyframes -global-indeterminate {
		from {
			left: -33%;
		}
		to {
			left: 100%;
		}
	}
</style>
