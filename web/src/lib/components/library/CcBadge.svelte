<script lang="ts">
	/** "CC n" on files that have subtitle tracks (DESIGN §9.2). */
	import type { LibraryFile } from '#lib/api';
	import { Badge } from '#lib/ui';

	let { file, class: klass = '' }: { file: LibraryFile; class?: string } = $props();
	const n = $derived(file.subtitles?.length ?? 0);
</script>

{#if n}
	<span
		class={['inline-flex', klass]}
		title="{n} subtitle track{n === 1 ? '' : 's'}"
		data-testid="cc-badge"
	>
		<Badge>CC {n}</Badge>
		<span class="sr-only">: {n} subtitle track{n === 1 ? '' : 's'}</span>
	</span>
{/if}
