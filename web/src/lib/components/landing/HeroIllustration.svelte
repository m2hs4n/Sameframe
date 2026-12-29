<script lang="ts">
	/**
	 * The landing page's hero picture (PRODUCTION §12.1): a laptop and a phone showing the same frame,
	 * one shared progress position and an "In sync" pill, on a soft accent glow. Drawn with
	 * HTML/SVG and the theme tokens, so it is sharp at any size and follows the theme. The
	 * progress creeps forward slowly — not at all when the visitor prefers reduced motion.
	 * Purely decorative: hidden from assistive technology.
	 */
</script>

{#snippet scene(id: string)}
	<svg viewBox="0 0 320 180" class="block h-full w-full" preserveAspectRatio="xMidYMid slice">
		<defs>
			<linearGradient id="{id}-sky" x1="0" y1="0" x2="0" y2="1">
				<stop offset="0" stop-color="var(--surface-3)" />
				<stop offset="0.62" stop-color="var(--accent)" stop-opacity="0.55" />
				<stop offset="1" stop-color="var(--accent)" stop-opacity="0.9" />
			</linearGradient>
			<linearGradient id="{id}-sea" x1="0" y1="0" x2="0" y2="1">
				<stop offset="0" stop-color="var(--accent)" stop-opacity="0.45" />
				<stop offset="1" stop-color="#000" stop-opacity="0.9" />
			</linearGradient>
		</defs>
		<rect width="320" height="180" fill="#000" />
		<rect width="320" height="122" fill="url(#{id}-sky)" />
		<circle cx="206" cy="112" r="26" fill="var(--accent)" />
		<circle cx="206" cy="112" r="40" fill="var(--accent)" opacity="0.18" />
		<rect y="120" width="320" height="60" fill="url(#{id}-sea)" />
		<g fill="var(--accent)" opacity="0.55">
			<rect x="176" y="128" width="60" height="2.5" rx="1.25" />
			<rect x="186" y="136" width="40" height="2" rx="1" />
			<rect x="194" y="143" width="24" height="1.6" rx="0.8" />
		</g>
		<path d="M0 124 L58 88 L96 108 L136 78 L190 124 Z" fill="#000" opacity="0.82" />
		<path d="M150 124 L232 96 L284 112 L320 100 L320 124 Z" fill="#000" opacity="0.66" />
		<path d="M0 166 Q40 156 88 162 L88 180 L0 180 Z" fill="#000" opacity="0.7" />
	</svg>
{/snippet}

{#snippet bar(compact: boolean)}
	<div
		class={[
			'flex items-center text-white/80',
			compact ? 'gap-2 px-2.5 py-2' : 'gap-3 px-3.5 py-2.5'
		]}
	>
		<svg viewBox="0 0 12 12" class={compact ? 'size-2.5' : 'size-3'}>
			<rect x="2" y="1.5" width="2.6" height="9" rx="0.8" fill="currentColor" />
			<rect x="7.4" y="1.5" width="2.6" height="9" rx="0.8" fill="currentColor" />
		</svg>
		{#if !compact}
			<span class="font-mono text-[11px] text-white/70 tabular">1:04:12</span>
		{/if}
		<div class="relative h-1 flex-1 rounded-full bg-white/20">
			<div class="hero-progress absolute inset-y-0 left-0 rounded-full bg-accent">
				<span
					class={[
						'absolute top-1/2 right-0 translate-x-1/2 -translate-y-1/2 rounded-full bg-white',
						compact ? 'size-2' : 'size-2.5'
					]}
				></span>
			</div>
		</div>
	</div>
{/snippet}

<div class="relative mx-auto aspect-[16/12] w-full max-w-[600px] select-none" aria-hidden="true">
	<!-- soft glow -->
	<div
		class="absolute inset-[6%] rounded-full bg-[radial-gradient(closest-side,var(--accent-soft),transparent)] blur-2xl"
	></div>

	<!-- laptop -->
	<div class="absolute top-[6%] left-0 w-[84%]">
		<div class="rounded-t-[14px] border border-line bg-surface p-[2.2%] pb-0 shadow-float">
			<div class="overflow-hidden rounded-t-[6px] bg-player">
				<div class="aspect-video">{@render scene('hl')}</div>
				<div class="bg-player">{@render bar(false)}</div>
			</div>
		</div>
		<div
			class="relative h-[10px] rounded-b-[10px] border border-t-0 border-line bg-surface-2 sm:h-[14px]"
		>
			<div
				class="absolute top-0 left-1/2 h-[4px] w-[16%] -translate-x-1/2 rounded-b-md bg-surface-3"
			></div>
		</div>
		<div class="mx-auto h-[6px] w-[104%] -translate-x-[2%] rounded-b-[12px] bg-surface-3/70"></div>
	</div>

	<!-- phone -->
	<div
		class="absolute right-0 bottom-[2%] w-[30%] rounded-[22px] border border-line bg-surface p-[1.6%] shadow-float sm:rounded-[26px]"
	>
		<div class="overflow-hidden rounded-[17px] bg-player sm:rounded-[20px]">
			<div class="flex justify-center pt-[6%] pb-[10%]">
				<span class="h-[5px] w-[30%] rounded-full bg-white/15"></span>
			</div>
			<div class="aspect-video">{@render scene('hp')}</div>
			{@render bar(true)}
			<div class="flex flex-col gap-[6px] px-[9%] pt-[8%] pb-[22%]">
				<span class="h-[5px] w-[70%] rounded-full bg-white/15"></span>
				<span class="h-[5px] w-[45%] rounded-full bg-white/10"></span>
				<span class="mt-[6%] h-[5px] w-[60%] self-end rounded-full bg-accent/50"></span>
				<span class="h-[5px] w-[35%] self-end rounded-full bg-accent/30"></span>
			</div>
		</div>
	</div>

	<!-- sync pill -->
	<div
		class="absolute bottom-[12%] left-[8%] inline-flex items-center gap-2 rounded-full border border-line bg-surface/95 px-3 py-1.5 text-xs font-medium text-text shadow-float backdrop-blur sm:px-3.5 sm:py-2 sm:text-sm"
	>
		<span class="relative flex size-2">
			<span class="hero-ping absolute inset-0 rounded-full bg-ok"></span>
			<span class="relative size-2 rounded-full bg-ok"></span>
		</span>
		In sync · <span class="tabular">4 ms</span>
	</div>
</div>

<style>
	.hero-progress {
		width: 57%;
		animation: hero-progress 240s linear infinite;
	}
	.hero-ping {
		animation: hero-ping 2.4s ease-out infinite;
	}
	@keyframes hero-progress {
		from {
			width: 57%;
		}
		to {
			width: 93%;
		}
	}
	@keyframes hero-ping {
		0% {
			transform: scale(1);
			opacity: 0.6;
		}
		80%,
		100% {
			transform: scale(2.6);
			opacity: 0;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.hero-progress,
		.hero-ping {
			animation: none !important;
		}
		.hero-ping {
			opacity: 0;
		}
	}
</style>
