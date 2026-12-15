<script lang="ts">
	import { Checkbox } from 'bits-ui';
	import Check from '@lucide/svelte/icons/check';
	import Minus from '@lucide/svelte/icons/minus';

	type Props = {
		checked?: boolean;
		indeterminate?: boolean;
		disabled?: boolean;
		/** Visible label. Without it pass `aria-label`. */
		label?: string;
		'aria-label'?: string;
		id?: string;
		name?: string;
		class?: string;
		onCheckedChange?: (checked: boolean) => void;
	};

	let {
		checked = $bindable(false),
		indeterminate = $bindable(false),
		disabled = false,
		label,
		id,
		name,
		class: klass = '',
		onCheckedChange,
		...rest
	}: Props = $props();
</script>

{#snippet box()}
	<Checkbox.Root
		bind:checked
		bind:indeterminate
		{disabled}
		{id}
		{name}
		{onCheckedChange}
		aria-label={label ? undefined : rest['aria-label']}
		class={[
			'peer relative inline-flex size-5 shrink-0 items-center justify-center rounded-[6px] border transition-colors duration-150 ease-out',
			'border-faint bg-surface-2 data-[state=checked]:border-accent data-[state=checked]:bg-accent',
			'data-[state=indeterminate]:border-accent data-[state=indeterminate]:bg-accent',
			'text-accent-ink disabled:cursor-not-allowed disabled:opacity-50',
			'before:absolute before:-inset-3 before:content-[""]',
			!label && klass
		]}
	>
		{#snippet children({ checked, indeterminate })}
			{#if indeterminate}
				<Minus size={14} strokeWidth={3} aria-hidden="true" />
			{:else if checked}
				<Check size={14} strokeWidth={3} aria-hidden="true" />
			{/if}
		{/snippet}
	</Checkbox.Root>
{/snippet}

{#if label}
	<label
		class={[
			'inline-flex min-h-11 cursor-pointer items-center gap-3 text-base text-text select-none sm:min-h-9',
			disabled && 'cursor-not-allowed opacity-60',
			klass
		]}
	>
		{@render box()}
		<span>{label}</span>
	</label>
{:else}
	{@render box()}
{/if}
