<script lang="ts" module>
	export type AvatarSize = 'xs' | 'sm' | 'md' | 'lg' | 'xl';

	/** Whether dark text reads better than white on a #rrggbb background. */
	export function prefersDarkInk(hex: string): boolean {
		const m = /^#?([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(hex);
		if (!m) return false;
		const [r, g, b] = m.slice(1).map((h) => {
			const c = parseInt(h, 16) / 255;
			return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
		});
		const l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
		// contrast vs white (1.05/(l+.05)) against contrast vs near-black ((l+.05)/.055)
		return (l + 0.05) / 0.055 > 1.05 / (l + 0.05);
	}
</script>

<script lang="ts">
	import { initials } from '../format';

	type Props = {
		name: string;
		/** "#rrggbb" — the user's avatarColor. */
		color?: string | null;
		size?: AvatarSize;
		/** Adds a ring in the page background colour (for stacks). */
		ring?: boolean;
		/** Decorative when the name is shown next to it. */
		decorative?: boolean;
		class?: string;
	};

	let {
		name,
		color,
		size = 'md',
		ring = false,
		decorative = false,
		class: klass = ''
	}: Props = $props();

	const sizes: Record<AvatarSize, string> = {
		xs: 'size-5 text-[9px]',
		sm: 'size-6 text-[10px]',
		md: 'size-8 text-xs',
		lg: 'size-10 text-sm',
		xl: 'size-16 text-lg'
	};
	const bg = $derived(color && /^#[0-9a-f]{6}$/i.test(color) ? color : null);
	const ink = $derived(bg && prefersDarkInk(bg) ? 'var(--ink-dark)' : 'var(--ink-light)');
</script>

<span
	class={[
		'inline-flex shrink-0 items-center justify-center rounded-full font-semibold tracking-tight select-none',
		!bg && 'bg-surface-3 text-text',
		ring && 'ring-2 ring-bg',
		sizes[size],
		klass
	]}
	style:background-color={bg}
	style:color={bg ? ink : undefined}
	role={decorative ? undefined : 'img'}
	aria-label={decorative ? undefined : name}
	aria-hidden={decorative ? 'true' : undefined}
	title={decorative ? undefined : name}
>
	{initials(name)}
</span>
