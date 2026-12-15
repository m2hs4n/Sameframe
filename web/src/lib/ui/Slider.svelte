<script lang="ts">
	import { Slider } from 'bits-ui';

	type Props = {
		value?: number;
		min?: number;
		max?: number;
		step?: number;
		/** Accessible name, e.g. "Seek" or "Volume". */
		label: string;
		/** Accessible value text, e.g. "12:04 of 1:42:10". */
		valueText?: string;
		disabled?: boolean;
		/** Buffered ranges in value units, drawn under the fill (seek bars). */
		buffered?: [number, number][];
		/** Fires continuously while dragging. */
		onValueChange?: (value: number) => void;
		/** Fires once on release — send `seek` from here. */
		onValueCommit?: (value: number) => void;
		size?: 'sm' | 'md';
		/** Track colours for use over video (always light on black). */
		onMedia?: boolean;
		class?: string;
	};

	let {
		value = $bindable(0),
		min = 0,
		max = 100,
		step = 1,
		label,
		valueText,
		disabled = false,
		buffered = [],
		onValueChange,
		onValueCommit,
		size = 'md',
		onMedia = false,
		class: klass = ''
	}: Props = $props();

	const span = $derived(Math.max(max - min, Number.EPSILON));
	const pct = (v: number) => `${((Math.min(max, Math.max(min, v)) - min) / span) * 100}%`;
</script>

<Slider.Root
	type="single"
	bind:value
	{min}
	{max}
	{step}
	{disabled}
	{onValueChange}
	{onValueCommit}
	class={[
		'group relative flex w-full touch-none items-center select-none data-[disabled]:cursor-not-allowed data-[disabled]:opacity-50',
		size === 'sm' ? 'h-6' : 'h-8',
		klass
	]}
>
	<span
		class={[
			'relative w-full grow overflow-hidden rounded-full transition-[height] duration-150 ease-out',
			size === 'sm' ? 'h-1' : 'h-1 group-hover:h-1.5',
			onMedia ? 'bg-white/25' : 'bg-surface-3'
		]}
	>
		{#each buffered as [a, b], i (i)}
			<span
				class={['absolute inset-y-0', onMedia ? 'bg-white/35' : 'bg-faint/50']}
				style:left={pct(a)}
				style:width="calc({pct(b)} - {pct(a)})"
			></span>
		{/each}
		<Slider.Range class="absolute h-full bg-accent" />
	</span>
	<Slider.Thumb
		index={0}
		aria-label={label}
		aria-valuetext={valueText}
		class={[
			'block rounded-full bg-accent shadow-sm transition-transform duration-150 ease-out',
			'hover:scale-110 focus-visible:scale-110 data-[active]:scale-125',
			size === 'sm' ? 'size-3' : 'size-3.5'
		]}
	/>
</Slider.Root>
