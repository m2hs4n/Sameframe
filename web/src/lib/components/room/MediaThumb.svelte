<script lang="ts" module>
	import type { MediaSource } from '#lib/api';
	export const SOURCE_LABEL: Record<MediaSource, string> = {
		youtube: 'YouTube',
		file: 'Library',
		direct: 'Link',
		hls: 'Stream'
	};
</script>

<script lang="ts">
	/** Small 16:9 thumbnail with a placeholder glyph (queue rows, previews, now playing). */
	import Clapperboard from '@lucide/svelte/icons/clapperboard';
	import Music from '@lucide/svelte/icons/music';
	import type { MediaKind } from '#lib/api';
	import { formatDuration } from '#lib/format.ts';

	type Props = {
		thumbnail: string | null;
		kind: MediaKind;
		duration?: number | null;
		class?: string;
	};
	let { thumbnail, kind, duration = null, class: klass = 'w-24' }: Props = $props();

	let failed = $state(false);
	$effect(() => {
		void thumbnail;
		failed = false;
	});
</script>

<div class={['relative aspect-video shrink-0 overflow-hidden rounded-[6px] bg-surface-3', klass]}>
	{#if thumbnail && !failed}
		<img
			src={thumbnail}
			alt=""
			loading="lazy"
			decoding="async"
			referrerpolicy="no-referrer"
			class="absolute inset-0 size-full object-cover"
			onerror={() => (failed = true)}
		/>
	{:else}
		<div class="absolute inset-0 flex items-center justify-center text-faint" aria-hidden="true">
			{#if kind === 'audio'}<Music size={18} strokeWidth={1.5} />{:else}<Clapperboard
					size={18}
					strokeWidth={1.5}
				/>{/if}
		</div>
	{/if}
	{#if duration != null}
		<span
			class="absolute right-1 bottom-1 rounded-[4px] bg-black/75 px-1 text-[11px] leading-4 font-medium text-white tabular"
		>
			{formatDuration(duration)}
		</span>
	{/if}
</div>
