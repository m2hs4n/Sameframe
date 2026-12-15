<script lang="ts">
	import type { HTMLTextareaAttributes } from 'svelte/elements';

	type Props = HTMLTextareaAttributes & {
		value?: string | null;
		invalid?: boolean;
		/** Grow with the content (up to max-height). */
		autosize?: boolean;
		ref?: HTMLTextAreaElement | null;
	};

	let {
		value = $bindable(),
		invalid = false,
		autosize = false,
		rows = 3,
		class: klass = '',
		ref = $bindable(null),
		...rest
	}: Props = $props();
</script>

<textarea
	bind:this={ref}
	bind:value
	{rows}
	aria-invalid={invalid ? 'true' : undefined}
	class={[
		'block w-full resize-y rounded-control border bg-surface-2 px-3 py-2.5 text-md text-text sm:text-base',
		'transition-colors duration-150 ease-out placeholder:text-faint hover:border-faint/60',
		'focus-visible:border-accent focus-visible:ring-2 focus-visible:ring-accent/30 focus-visible:outline-none',
		'disabled:cursor-not-allowed disabled:opacity-60',
		autosize && '[field-sizing:content] max-h-48 resize-none',
		invalid ? 'border-danger' : 'border-line',
		klass
	]}
	{...rest}></textarea>
