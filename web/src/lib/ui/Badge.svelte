<script lang="ts" module>
	export type BadgeTone = 'neutral' | 'accent' | 'ok' | 'warn' | 'danger' | 'info';
</script>

<script lang="ts">
	import type { LucideIcon } from '@lucide/svelte';
	import type { Snippet } from 'svelte';

	type Props = {
		tone?: BadgeTone;
		/** Leading status dot. */
		dot?: boolean;
		/** Pulse the dot (e.g. reconnecting). */
		pulse?: boolean;
		icon?: LucideIcon;
		/** Moving shimmer (e.g. "Processing…"). */
		shimmer?: boolean;
		size?: 'sm' | 'md';
		class?: string;
		children: Snippet;
	};

	let {
		tone = 'neutral',
		dot = false,
		pulse = false,
		icon: Icon,
		shimmer = false,
		size = 'sm',
		class: klass = '',
		children
	}: Props = $props();

	const tones: Record<BadgeTone, string> = {
		neutral: 'bg-surface-3 text-muted',
		accent: 'bg-accent-soft text-accent',
		ok: 'bg-ok/14 text-ok',
		warn: 'bg-warn/14 text-warn',
		danger: 'bg-danger/14 text-danger',
		info: 'bg-info/14 text-info'
	};
</script>

<span
	class={[
		'inline-flex max-w-full shrink-0 items-center gap-1.5 rounded-full font-medium whitespace-nowrap',
		size === 'sm' ? 'h-5 px-2 text-xs' : 'h-6 px-2.5 text-sm',
		tones[tone],
		shimmer && 'relative overflow-hidden',
		klass
	]}
>
	{#if dot}
		<span
			class={['size-1.5 shrink-0 rounded-full bg-current', pulse && 'animate-pulse-dot']}
			aria-hidden="true"
		></span>
	{/if}
	{#if Icon}<Icon size={12} strokeWidth={2} aria-hidden="true" />{/if}
	<span class="truncate">{@render children()}</span>
	{#if shimmer}
		<span
			class="pointer-events-none absolute inset-0 animate-shimmer bg-[linear-gradient(90deg,transparent_0%,color-mix(in_srgb,currentColor_18%,transparent)_50%,transparent_100%)] bg-[length:200%_100%]"
			aria-hidden="true"
		></span>
	{/if}
</span>
