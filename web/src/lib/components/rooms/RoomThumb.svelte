<script lang="ts">
	import Clapperboard from '@lucide/svelte/icons/clapperboard';
	import Music from '@lucide/svelte/icons/music';
	import type { NowPlaying } from '#lib/api';

	type Props = { nowPlaying: NowPlaying | null; class?: string };
	let { nowPlaying, class: klass = '' }: Props = $props();

	let failed = $state(false);
	$effect(() => {
		void nowPlaying?.thumbnail;
		failed = false;
	});
	const src = $derived(!failed ? nowPlaying?.thumbnail : null);
</script>

<!-- 16:9 thumbnail of what is playing, or a quiet placeholder pattern. -->
<div class={['relative aspect-video w-full overflow-hidden bg-surface-2', klass]}>
	{#if src}
		<img
			{src}
			alt=""
			loading="lazy"
			decoding="async"
			referrerpolicy="no-referrer"
			class="absolute inset-0 size-full object-cover"
			onerror={() => (failed = true)}
		/>
	{:else}
		<div
			class="absolute inset-0 bg-[radial-gradient(var(--line)_1px,transparent_1.2px)] [background-size:14px_14px] opacity-80"
			aria-hidden="true"
		></div>
		<div class="absolute inset-0 flex items-center justify-center text-faint" aria-hidden="true">
			{#if nowPlaying?.kind === 'audio'}
				<Music size={28} strokeWidth={1.5} />
			{:else}
				<Clapperboard size={28} strokeWidth={1.5} />
			{/if}
		</div>
	{/if}
</div>
