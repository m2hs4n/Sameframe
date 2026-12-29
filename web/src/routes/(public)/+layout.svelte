<script lang="ts">
	import type { LayoutProps } from './$types';
	import Wordmark from '#lib/components/shell/Wordmark.svelte';
	import { site } from '#lib/site.svelte.ts';
	let { children }: LayoutProps = $props();
</script>

<!-- Signed-out pages: one centred 360 px card (DESIGN §5.1). -->
<main
	class="relative flex min-h-dvh flex-col items-center justify-center px-4 pt-[max(40px,env(safe-area-inset-top))] pb-[max(40px,env(safe-area-inset-bottom))]"
>
	<div
		class="pointer-events-none absolute inset-x-0 top-0 h-72 bg-[radial-gradient(60%_100%_at_50%_0%,var(--accent-soft),transparent)]"
		aria-hidden="true"
	></div>
	<div class="relative flex w-full max-w-[360px] flex-col items-center gap-8">
		<!-- Production: the wordmark leads back to the landing page. -->
		<Wordmark size="lg" href={site.production ? '/' : null} label={site.name} />
		{@render children()}
	</div>
</main>
