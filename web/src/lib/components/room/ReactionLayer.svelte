<script lang="ts">
	/**
	 * Reactions floating up over the right side of the picture for 2 s, with the sender's avatar
	 * (DESIGN §8.3). Animated with the Web Animations API so reduced motion gets its own variant
	 * (a fade in place) instead of the global "no animation" rule cutting it to nothing.
	 */
	import { Avatar } from '#lib/ui';
	import { REACTION_SHOW_MS } from '#lib/room/reactions.ts';
	import type { RoomStore } from '#lib/room/room.svelte.ts';

	let { store }: { store: RoomStore } = $props();

	function float(node: HTMLElement) {
		const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
		const rise = Math.round((node.parentElement?.clientHeight ?? 300) * 0.45);
		const frames: Keyframe[] = reduced
			? [{ opacity: 0 }, { opacity: 1, offset: 0.12 }, { opacity: 1, offset: 0.8 }, { opacity: 0 }]
			: [
					{ opacity: 0, transform: 'translateY(0) scale(0.7)' },
					{ opacity: 1, transform: `translateY(-${rise * 0.15}px) scale(1)`, offset: 0.15 },
					{ opacity: 1, offset: 0.75 },
					{ opacity: 0, transform: `translateY(-${rise}px) scale(1)` }
				];
		const a = node.animate(frames, {
			duration: REACTION_SHOW_MS,
			easing: reduced ? 'linear' : 'cubic-bezier(0.16, 1, 0.3, 1)',
			fill: 'forwards'
		});
		return { destroy: () => a.cancel() };
	}

	const userOf = (id: string) => store.memberById(id)?.user;
</script>

<div
	class="pointer-events-none absolute inset-y-0 right-[8%] z-[15] w-48"
	aria-hidden="true"
	data-testid="reactions"
>
	{#each store.reactions as r (r.id)}
		{@const u = userOf(r.userId)}
		<span
			use:float
			class="absolute flex items-center gap-1 opacity-0"
			style:left="{(r.id * 29) % 72}%"
			style:bottom="{4 + ((r.id * 7) % 4) * 0.75}rem"
			data-testid="reaction"
			data-emoji={r.emoji}
		>
			<span class="text-3xl leading-none drop-shadow-[0_2px_6px_rgba(0,0,0,0.6)]">{r.emoji}</span>
			{#if u}<Avatar name={u.name} color={u.avatarColor} size="xs" decorative />{/if}
		</span>
	{/each}
</div>
