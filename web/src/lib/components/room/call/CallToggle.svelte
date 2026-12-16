<script lang="ts">
	/** Microphone / camera on-off button (pressed = on). Off reads as a struck, red-tinted icon. */
	import Mic from '@lucide/svelte/icons/mic';
	import MicOff from '@lucide/svelte/icons/mic-off';
	import Video from '@lucide/svelte/icons/video';
	import VideoOff from '@lucide/svelte/icons/video-off';
	import { Tooltip } from '#lib/ui';

	type Props = {
		kind: 'mic' | 'camera';
		on: boolean;
		/** Before joining the toggles say how you will enter. */
		preJoin?: boolean;
		/** Over the picture (bubbles): light on dark. */
		onMedia?: boolean;
		round?: boolean;
		/** The browser's permission prompt is open: a click cancels. */
		busy?: boolean;
		onclick: () => void;
	};
	let {
		kind,
		on,
		preJoin = false,
		onMedia = false,
		round = false,
		busy = false,
		onclick
	}: Props = $props();

	const Icon = $derived(kind === 'mic' ? (on ? Mic : MicOff) : on ? Video : VideoOff);
	const noun = $derived(kind === 'mic' ? 'microphone' : 'camera');
	const tip = $derived(
		busy
			? `Waiting for ${noun} access…`
			: preJoin
				? `Join with the ${noun} ${on ? 'on' : 'off'}`
				: kind === 'mic'
					? on
						? 'Mute microphone'
						: 'Unmute microphone'
					: on
						? 'Turn camera off'
						: 'Turn camera on'
	);
</script>

<Tooltip text={tip}>
	{#snippet children(props)}
		<button
			{...props}
			type="button"
			class={[
				'inline-flex size-[44px] shrink-0 items-center justify-center border transition-colors duration-150 sm:size-10',
				busy && 'animate-pulse',
				round ? 'rounded-full' : 'rounded-control',
				onMedia
					? on
						? 'border-white/20 bg-black/55 text-white hover:bg-black/70'
						: 'border-transparent bg-white/90 text-black hover:bg-white'
					: on
						? 'border-line bg-surface-2 text-text hover:bg-surface-3'
						: 'border-danger/30 bg-danger/12 text-danger hover:bg-danger/20'
			]}
			aria-label={kind === 'mic' ? 'Microphone' : 'Camera'}
			aria-pressed={on}
			aria-busy={busy || undefined}
			data-testid="toggle-{kind}"
			{onclick}
		>
			<Icon size={18} strokeWidth={1.75} aria-hidden="true" />
		</button>
	{/snippet}
</Tooltip>
