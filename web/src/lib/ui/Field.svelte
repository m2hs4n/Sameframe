<script lang="ts" module>
	/** Attributes Field hands to its control: spread them onto the Input/Select/Textarea. */
	export type FieldControlProps = {
		id: string;
		'aria-describedby'?: string;
		'aria-invalid'?: 'true';
		invalid: boolean;
		required?: boolean;
	};
</script>

<script lang="ts">
	import type { Snippet } from 'svelte';

	type Props = {
		label: string;
		/** Muted help text under the control. Hidden while an error is shown. */
		hint?: string | null;
		/** Error text; also marks the control invalid. */
		error?: string | null;
		required?: boolean;
		/** Visually hide the label (it stays available to screen readers). */
		hideLabel?: boolean;
		/** Something on the right of the label row, e.g. a "Generate" button. */
		labelAside?: Snippet;
		id?: string;
		class?: string;
		children: Snippet<[FieldControlProps]>;
	};

	let {
		label,
		hint,
		error,
		required = false,
		hideLabel = false,
		labelAside,
		id = `f-${Math.random().toString(36).slice(2, 9)}`,
		class: klass = '',
		children
	}: Props = $props();

	const describedBy = $derived(error ? `${id}-error` : hint ? `${id}-hint` : undefined);
</script>

<div class={['flex flex-col gap-1.5', klass]}>
	<div class={['flex min-h-5 items-center justify-between gap-2', hideLabel && 'sr-only']}>
		<label for={id} class="text-sm font-medium text-text">
			{label}
		</label>
		{@render labelAside?.()}
	</div>
	{@render children({
		id,
		'aria-describedby': describedBy,
		'aria-invalid': error ? 'true' : undefined,
		invalid: !!error,
		required: required || undefined
	})}
	{#if error}
		<p id="{id}-error" class="text-sm text-danger" role="alert">{error}</p>
	{:else if hint}
		<p id="{id}-hint" class="text-sm text-muted">{hint}</p>
	{/if}
</div>
