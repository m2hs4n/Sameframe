<script lang="ts">
	import Eye from '@lucide/svelte/icons/eye';
	import EyeOff from '@lucide/svelte/icons/eye-off';
	import type { HTMLInputAttributes } from 'svelte/elements';
	import { Input } from '#lib/ui';

	type Props = Omit<HTMLInputAttributes, 'type' | 'size'> & {
		value?: string;
		invalid?: boolean;
		ref?: HTMLInputElement | null;
		/** Show the password as plain text. */
		visible?: boolean;
	};

	let {
		value = $bindable(''),
		ref = $bindable(null),
		visible = $bindable(false),
		...rest
	}: Props = $props();
</script>

<Input bind:value bind:ref type={visible ? 'text' : 'password'} spellcheck={false} {...rest}>
	{#snippet trailing()}
		<button
			type="button"
			class="inline-flex size-9 items-center justify-center rounded-[6px] text-muted transition-colors duration-150 hover:bg-surface-3 hover:text-text sm:size-8"
			aria-label={visible ? 'Hide password' : 'Show password'}
			aria-pressed={visible}
			onclick={() => (visible = !visible)}
		>
			{#if visible}
				<EyeOff size={18} strokeWidth={1.75} aria-hidden="true" />
			{:else}
				<Eye size={18} strokeWidth={1.75} aria-hidden="true" />
			{/if}
		</button>
	{/snippet}
</Input>
