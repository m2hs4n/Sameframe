<script lang="ts">
	/**
	 * The YouTube player switch (DESIGN §9.1): YouTube's own controls or Matinee's bar, per
	 * viewer and remembered. In the player strip (YouTube controls) it shows the mode's name; in
	 * Matinee's control bar it collapses to an icon on narrow screens.
	 */
	import ChevronDown from '@lucide/svelte/icons/chevron-down';
	import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
	import { Button, Menu, type MenuEntry } from '#lib/ui';
	import { youtubeMode, type YouTubeMode } from './youtube-mode.svelte';

	type Props = { inBar?: boolean; open?: boolean };
	let { inBar = false, open = $bindable(false) }: Props = $props();

	const LABEL: Record<YouTubeMode, string> = {
		native: 'YouTube controls',
		matinee: 'Matinee controls'
	};
	const mode = $derived(youtubeMode.mode);
	const items = $derived<MenuEntry[]>([
		{
			label: LABEL.native,
			description: 'Quality and subtitles from YouTube. A click on the video pauses for everyone.',
			checked: mode === 'native',
			onSelect: () => youtubeMode.set('native')
		},
		{
			label: LABEL.matinee,
			description: 'Matinee’s bar. Clicks on the video do nothing.',
			checked: mode === 'matinee',
			onSelect: () => youtubeMode.set('matinee')
		}
	]);
</script>

<Menu {items} label="YouTube player" side="top" align="end" bind:open>
	{#snippet trigger(props)}
		<Button
			{...props}
			variant="media"
			size="sm"
			icon={inBar ? SlidersHorizontal : undefined}
			iconRight={inBar ? undefined : ChevronDown}
			aria-label="YouTube player: {LABEL[mode]}"
			data-testid="youtube-mode"
			class={inBar ? 'max-sm:px-2' : ''}
		>
			<span class={inBar ? 'max-sm:hidden' : ''}>{LABEL[mode]}</span>
		</Button>
	{/snippet}
</Menu>
