<script lang="ts" module>
	/** `media`: light-on-dark for controls drawn over video (same in both themes). */
	export type ButtonVariant = 'primary' | 'secondary' | 'ghost' | 'danger' | 'media';
	export type ButtonSize = 'sm' | 'md';
</script>

<script lang="ts">
	import type { LucideIcon } from '@lucide/svelte';
	import type { Snippet } from 'svelte';
	import type { HTMLButtonAttributes } from 'svelte/elements';
	import Spinner from './Spinner.svelte';
	import Tooltip from './Tooltip.svelte';

	type Props = Omit<HTMLButtonAttributes, 'children'> & {
		variant?: ButtonVariant;
		size?: ButtonSize;
		/** Shows a spinner and blocks clicks. */
		loading?: boolean;
		/** Leading icon (Lucide component). Without children the button is icon-only. */
		icon?: LucideIcon;
		/** Trailing icon. */
		iconRight?: LucideIcon;
		/** Full width. */
		block?: boolean;
		/** Renders an <a> instead of a <button>. */
		href?: string;
		target?: string;
		rel?: string;
		download?: string | boolean;
		/**
		 * Disables the button but keeps it focusable and explains why in a tooltip
		 * (DESIGN §1.4: never silently disabled).
		 */
		disabledReason?: string | null;
		/** Optional tooltip for an enabled button (e.g. icon-only buttons). */
		tooltip?: string | null;
		ref?: HTMLElement | null;
		children?: Snippet;
	};

	let {
		variant = 'secondary',
		size = 'md',
		loading = false,
		icon: Icon,
		iconRight: IconRight,
		block = false,
		href,
		target,
		rel,
		download,
		disabled = false,
		disabledReason = null,
		tooltip = null,
		type = 'button',
		class: klass = '',
		ref = $bindable(null),
		children,
		onclick,
		...rest
	}: Props = $props();

	const iconOnly = $derived(!children && !!Icon);
	const inactive = $derived(disabled || !!disabledReason || loading);

	if (import.meta.env.DEV) {
		$effect(() => {
			if (iconOnly && !rest['aria-label']) {
				console.warn('[Button] icon-only buttons need an aria-label');
			}
		});
	}

	const variants: Record<ButtonVariant, string> = {
		primary: 'bg-accent text-accent-ink hover:brightness-110 active:brightness-95 font-semibold',
		secondary: 'bg-surface-2 text-text border border-line hover:bg-surface-3 active:bg-surface-3',
		ghost: 'text-text hover:bg-surface-2 active:bg-surface-3',
		danger:
			'bg-danger/12 text-danger border border-danger/30 hover:bg-danger/20 active:bg-danger/25 font-semibold',
		media: 'text-white hover:bg-white/15 active:bg-white/20'
	};

	const sizes = $derived(
		iconOnly
			? size === 'sm'
				? 'size-9 sm:size-8'
				: 'size-11 sm:size-10'
			: size === 'sm'
				? 'h-9 px-3 text-sm gap-1.5 sm:h-8'
				: 'h-11 px-4 gap-2 sm:h-10'
	);

	const classes = $derived([
		'relative inline-flex shrink-0 items-center justify-center rounded-control font-medium whitespace-nowrap select-none',
		'transition-[background-color,filter,color,opacity] duration-150 ease-out',
		variants[variant],
		sizes,
		block && 'w-full',
		inactive && 'pointer-events-auto opacity-50 hover:brightness-100',
		(disabled || disabledReason) && 'cursor-not-allowed',
		loading && 'cursor-wait',
		klass
	]);

	const iconSize = $derived(size === 'sm' ? 16 : 18);

	function handleClick(e: MouseEvent & { currentTarget: EventTarget & HTMLButtonElement }) {
		if (inactive) {
			e.preventDefault();
			e.stopPropagation();
			return;
		}
		onclick?.(e);
	}
</script>

{#snippet inner()}
	{#if loading}
		<span class="absolute inset-0 flex items-center justify-center">
			<Spinner size={iconSize} />
		</span>
	{/if}
	<span class={['contents', loading && '[&>*]:invisible']}>
		{#if Icon}<Icon size={iconSize} strokeWidth={1.75} aria-hidden="true" />{/if}
		{#if children}<span class="truncate">{@render children()}</span>{/if}
		{#if IconRight}<IconRight size={iconSize} strokeWidth={1.75} aria-hidden="true" />{/if}
	</span>
{/snippet}

{#snippet element(extra: Record<string, unknown>)}
	{#if href && !inactive}
		<a
			bind:this={ref}
			{href}
			{target}
			{rel}
			{download}
			class={classes}
			{...rest as Record<string, unknown>}
			{...extra}
		>
			{@render inner()}
		</a>
	{:else}
		<button
			bind:this={ref}
			{type}
			class={classes}
			disabled={disabled && !disabledReason ? true : undefined}
			aria-disabled={inactive ? 'true' : undefined}
			aria-busy={loading ? 'true' : undefined}
			{...rest}
			{...extra}
			onclick={(e) => {
				(extra.onclick as ((ev: MouseEvent) => void) | undefined)?.(e);
				handleClick(e);
			}}
		>
			{@render inner()}
		</button>
	{/if}
{/snippet}

{#if disabledReason || tooltip}
	<Tooltip text={disabledReason || tooltip}>
		{#snippet children(props)}
			{@render element(props)}
		{/snippet}
	</Tooltip>
{:else}
	{@render element({})}
{/if}
