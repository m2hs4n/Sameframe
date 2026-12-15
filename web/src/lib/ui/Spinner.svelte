<script lang="ts">
	type Props = { size?: number; class?: string; label?: string };
	let { size = 16, class: klass = '', label }: Props = $props();
</script>

<svg
	class={['animate-spin', klass]}
	width={size}
	height={size}
	viewBox="0 0 24 24"
	fill="none"
	role={label ? 'img' : undefined}
	aria-label={label}
	aria-hidden={label ? undefined : 'true'}
>
	<circle cx="12" cy="12" r="9" stroke="currentColor" stroke-opacity="0.25" stroke-width="2.5" />
	<path d="M21 12a9 9 0 0 0-9-9" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" />
</svg>
