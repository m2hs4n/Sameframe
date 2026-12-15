<script lang="ts">
	type Props = {
		/** Size it with classes, e.g. `h-4 w-32`. */
		class?: string;
		rounded?: 'control' | 'card' | 'full' | 'sm';
	};
	let { class: klass = '', rounded = 'sm' }: Props = $props();
	const radii = {
		control: 'rounded-control',
		card: 'rounded-card',
		full: 'rounded-full',
		sm: 'rounded'
	};
</script>

<div class={['shimmer', radii[rounded], klass]} aria-hidden="true"></div>
