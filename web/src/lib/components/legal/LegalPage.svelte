<script lang="ts">
	import { afterNavigate } from '$app/navigation';
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';
	import type { LegalDoc } from '#lib/api';
	import { site } from '#lib/site.svelte.ts';
	import Wordmark from '#lib/components/shell/Wordmark.svelte';

	/**
	 * Terms / Privacy (PRODUCTION §12.2): the operator's plain text with its line breaks, nothing
	 * turned into markup, at a readable line length, with a way back.
	 */
	type Props = { doc: LegalDoc; text: string };
	let { doc, text }: Props = $props();

	const title = $derived(doc === 'terms' ? 'Terms of use' : 'Privacy policy');

	/** Back to the page of this site the visitor came from (e.g. the sign-up form), else home. */
	let cameFromApp = $state(false);
	afterNavigate(({ from }) => {
		cameFromApp = !!from?.url;
	});

	function back(e: MouseEvent) {
		if (cameFromApp) {
			e.preventDefault();
			history.back();
		}
	}
</script>

<svelte:head><title>{site.title(title)}</title></svelte:head>

<header class="border-b border-line">
	<div class="mx-auto flex h-14 max-w-[760px] items-center px-5 sm:px-8">
		<Wordmark href="/" size="md" label={site.name} />
	</div>
</header>
<main class="mx-auto max-w-[760px] px-5 pt-8 pb-20 sm:px-8 sm:pt-12">
	<a
		href="/"
		onclick={back}
		class="inline-flex items-center gap-1.5 rounded-control text-sm font-medium text-muted hover:text-text"
	>
		<ArrowLeft size={16} strokeWidth={1.75} aria-hidden="true" />
		Back
	</a>
	<h1 class="mt-6 text-xl font-semibold tracking-tight sm:text-2xl">{title}</h1>
	<div class="mt-6 max-w-[68ch] text-md break-words whitespace-pre-wrap text-text/90">{text}</div>
</main>
