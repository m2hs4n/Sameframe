<script lang="ts">
	import { Tabs } from 'bits-ui';
	import type { Snippet } from 'svelte';

	type Props = { value: string; class?: string; children: Snippet };
	let { value, class: klass = '', children }: Props = $props();
</script>

<Tabs.Content {value} class={['min-h-0 outline-none', klass]}>
	{@render children()}
</Tabs.Content>
