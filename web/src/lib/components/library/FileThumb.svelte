<script lang="ts">
	import AudioLines from '@lucide/svelte/icons/audio-lines';
	import Film from '@lucide/svelte/icons/film';
	import type { LibraryFile } from '#lib/api';
	import { formatDuration } from '#lib/format.ts';

	type Props = {
		file: Pick<LibraryFile, 'thumbnail' | 'kind' | 'duration' | 'status'>;
		/** Show the duration badge (grid cards). */
		duration?: boolean;
		/** Icon size for the placeholder. */
		iconSize?: number;
		class?: string;
	};
	let { file, duration = false, iconSize = 28, class: klass = '' }: Props = $props();

	let broken = $state(false);
	$effect(() => {
		void file.thumbnail;
		broken = false;
	});
	const Icon = $derived(file.kind === 'audio' ? AudioLines : Film);
</script>

<div class={['relative overflow-hidden bg-surface-2', klass]}>
	{#if file.thumbnail && !broken}
		<img
			src={file.thumbnail}
			alt=""
			loading="lazy"
			decoding="async"
			draggable="false"
			class="absolute inset-0 size-full object-cover"
			onerror={() => (broken = true)}
		/>
	{:else}
		<div
			class={[
				'absolute inset-0 flex items-center justify-center text-faint',
				file.status === 'processing' && 'shimmer'
			]}
		>
			<Icon size={iconSize} strokeWidth={1.5} aria-hidden="true" />
		</div>
	{/if}
	{#if duration && file.duration != null}
		<span
			class="absolute right-1.5 bottom-1.5 rounded-[4px] bg-black/75 px-1.5 py-px text-xs font-medium text-white tabular"
		>
			{formatDuration(file.duration)}
		</span>
	{/if}
</div>
