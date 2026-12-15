<script lang="ts">
	import Check from '@lucide/svelte/icons/check';
	import { AVATAR_COLORS } from '#lib/avatar-colors.ts';
	import { prefersDarkInk } from '#lib/ui/Avatar.svelte';

	type Props = { value: string; label?: string; id?: string };
	let { value = $bindable(), label = 'Avatar colour', id }: Props = $props();

	let buttons: HTMLButtonElement[] = $state([]);
	const current = $derived(
		AVATAR_COLORS.findIndex((c) => c.value.toLowerCase() === value?.toLowerCase())
	);

	function onkeydown(e: KeyboardEvent, i: number) {
		const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
		if (!step) return;
		e.preventDefault();
		const next = (i + step + AVATAR_COLORS.length) % AVATAR_COLORS.length;
		value = AVATAR_COLORS[next].value;
		buttons[next]?.focus();
	}
</script>

<div {id} role="radiogroup" aria-label={label} class="grid grid-cols-6 gap-2 sm:flex sm:flex-wrap">
	{#each AVATAR_COLORS as c, i (c.value)}
		{@const selected = i === current}
		<button
			bind:this={buttons[i]}
			type="button"
			role="radio"
			aria-checked={selected}
			aria-label={c.name}
			title={c.name}
			tabindex={selected || (current === -1 && i === 0) ? 0 : -1}
			onclick={() => (value = c.value)}
			onkeydown={(e) => onkeydown(e, i)}
			class={[
				'flex aspect-square w-full items-center justify-center rounded-full transition-transform duration-150 ease-out hover:scale-105 sm:size-9',
				selected && 'ring-2 ring-text ring-offset-2 ring-offset-surface'
			]}
			style:background-color={c.value}
			style:color={prefersDarkInk(c.value) ? 'var(--ink-dark)' : 'var(--ink-light)'}
		>
			{#if selected}<Check size={16} strokeWidth={2.5} aria-hidden="true" />{/if}
		</button>
	{/each}
</div>
