<script lang="ts">
	import { Switch } from 'bits-ui';

	type Props = {
		checked?: boolean;
		disabled?: boolean;
		/** Visible label. Without it pass `aria-label`. */
		label?: string;
		/** Muted second line under the label. */
		description?: string;
		'aria-label'?: string;
		id?: string;
		name?: string;
		size?: 'sm' | 'md';
		class?: string;
		onCheckedChange?: (checked: boolean) => void;
	};

	let {
		checked = $bindable(false),
		disabled = false,
		label,
		description,
		id = `sw-${Math.random().toString(36).slice(2, 9)}`,
		name,
		size = 'md',
		class: klass = '',
		onCheckedChange,
		...rest
	}: Props = $props();
</script>

{#snippet control()}
	<Switch.Root
		bind:checked
		{disabled}
		{id}
		{name}
		{onCheckedChange}
		aria-label={label ? undefined : rest['aria-label']}
		aria-describedby={description ? `${id}-desc` : undefined}
		class={[
			'group relative inline-flex shrink-0 items-center rounded-full border border-transparent transition-colors duration-150 ease-out',
			'bg-surface-3 disabled:cursor-not-allowed disabled:opacity-50 data-[state=checked]:bg-accent',
			'before:absolute before:-inset-2 before:content-[""]',
			size === 'sm' ? 'h-5 w-8' : 'h-6 w-10',
			!label && klass
		]}
	>
		<Switch.Thumb
			class={[
				'pointer-events-none block rounded-full bg-[var(--ink-light)] shadow-sm transition-transform duration-150 ease-out',
				'group-data-[state=checked]:bg-accent-ink',
				size === 'sm'
					? 'size-4 translate-x-0.5 data-[state=checked]:translate-x-3'
					: 'size-5 translate-x-0.5 data-[state=checked]:translate-x-4'
			]}
		/>
	</Switch.Root>
{/snippet}

{#if label}
	<div class={['flex min-h-11 items-center justify-between gap-4 py-1.5 sm:min-h-10', klass]}>
		<div class="flex min-w-0 flex-col">
			<label for={id} class={['text-base text-text', disabled ? 'opacity-60' : 'cursor-pointer']}>
				{label}
			</label>
			{#if description}
				<span id="{id}-desc" class="text-sm text-muted">{description}</span>
			{/if}
		</div>
		{@render control()}
	</div>
{:else}
	{@render control()}
{/if}
