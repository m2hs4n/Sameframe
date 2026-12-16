<script lang="ts">
	/**
	 * A camera picture. Always muted: call audio plays through the call store's own audio
	 * elements, so a tile that is hidden, collapsed or re-rendered never cuts a voice.
	 */
	type Props = { stream: MediaStream; mirror?: boolean; fit?: 'cover' | 'contain'; class?: string };
	let { stream, mirror = false, fit = 'cover', class: klass = '' }: Props = $props();

	let el = $state<HTMLVideoElement | null>(null);

	$effect(() => {
		const v = el;
		if (!v) return;
		if (v.srcObject !== stream) v.srcObject = stream;
		v.play().catch(() => {
			/* autoplay of a muted inline video is allowed; ignore transient aborts */
		});
	});
</script>

<video
	bind:this={el}
	class={[
		'size-full bg-black',
		fit === 'cover' ? 'object-cover' : 'object-contain',
		mirror && '-scale-x-100',
		klass
	]}
	autoplay
	playsinline
	muted
	disablepictureinpicture
	data-testid="call-video"
></video>
