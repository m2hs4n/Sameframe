<script lang="ts">
	/**
	 * The landing page (PRODUCTION §12.1): `/` for signed-out visitors in production mode. One page —
	 * bar, hero, how it works, features, pricing, demo, questions, open source, footer.
	 * Everything the operator wrote (name, texts, plans, contact) is rendered as text.
	 */
	import ArrowRight from '@lucide/svelte/icons/arrow-right';
	import Captions from '@lucide/svelte/icons/captions';
	import ChevronDown from '@lucide/svelte/icons/chevron-down';
	import Film from '@lucide/svelte/icons/film';
	import Gauge from '@lucide/svelte/icons/gauge';
	import Hand from '@lucide/svelte/icons/hand';
	import Link from '@lucide/svelte/icons/link';
	import Video from '@lucide/svelte/icons/video';
	import type { Plan } from '#lib/api';
	import { site } from '#lib/site.svelte.ts';
	import { Button } from '#lib/ui';
	import Wordmark from '#lib/components/shell/Wordmark.svelte';
	import PlanCard from '#lib/components/billing/PlanCard.svelte';
	import PlanGrid from '#lib/components/billing/PlanGrid.svelte';
	import { planAction } from '#lib/billing/plans.ts';
	import HeroIllustration from './HeroIllustration.svelte';
	import { HERO_TEXT, HERO_TITLE, STEPS, contactHref, faqs } from './copy';

	const info = $derived(site.info);
	const signupHref = $derived(info.signupOpen ? '/signup' : '/login');
	const demoHref = $derived(info.signupOpen ? '/signup?demo=1' : '/login?next=%2Fdemo');
	/** Closed sign-up: only those who have an account can buy, so the cards say where they lead. */
	const cardAction = (plan: Plan) => {
		const action = planAction(plan, { account: null, payments: info.payments });
		return info.signupOpen ? action : { ...action, label: 'Sign in' };
	};
	const plans = $derived(info.plans);
	const questions = $derived(faqs(info));
	const contactLink = $derived(contactHref(info.contact));

	const FEATURES = [
		{
			icon: Gauge,
			title: 'In sync to the frame',
			text: 'Play, pause and seek reach every screen at once, and drift is corrected while you watch.'
		},
		{
			icon: Film,
			title: 'YouTube, links and your own files',
			text: 'Paste a YouTube or video link, or play a film from your own library.'
		},
		{
			icon: Video,
			title: 'Voice and video while you watch',
			text: 'Talk and see each other next to the film, without a second app.'
		},
		{
			icon: Captions,
			title: 'Subtitles for each viewer',
			text: 'Everyone picks their own language, size and timing.'
		},
		{
			icon: Link,
			title: 'A public link, no account needed',
			text: 'Friends open the link, type a name and they’re in the room.'
		},
		{
			icon: Hand,
			title: 'You decide who controls playback',
			text: 'Hand the remote to everyone, to a few, or keep it to yourself.'
		}
	];
</script>

<svelte:head>
	<title>{info.tagline ? `${info.siteName} — ${info.tagline}` : info.siteName}</title>
	<meta name="description" content={info.heroText || HERO_TEXT} />
</svelte:head>

<a
	href="#main"
	class="sr-only z-50 rounded-control bg-accent px-3 py-2 text-accent-ink focus:not-sr-only focus:fixed focus:top-2 focus:left-2"
>
	Skip to content
</a>

<header
	class="sticky top-0 z-30 border-b border-line/70 bg-bg/80 pt-safe backdrop-blur-md supports-[not(backdrop-filter:blur(1px))]:bg-bg"
>
	<div class="landing-wrap flex h-14 items-center gap-3 md:h-16">
		<Wordmark href="/" size="md" label={info.siteName} class="mr-auto" />
		<nav aria-label="Main" class="flex items-center gap-1">
			<a href="#how" class="landing-link hidden md:inline-flex">How it works</a>
			{#if plans.length}<a href="#pricing" class="landing-link hidden md:inline-flex">
					Pricing
				</a>{/if}
			<a href="/login" class="landing-link">Sign in</a>
		</nav>
		{#if info.signupOpen}
			<Button variant="primary" size="sm" href="/signup" class="max-[379px]:hidden">
				Get started
			</Button>
		{/if}
	</div>
</header>

<main id="main">
	<!-- Hero -->
	<section
		class="landing-wrap grid items-center gap-12 pt-12 pb-20 md:pt-20 lg:grid-cols-[minmax(0,1fr)_minmax(0,1.05fr)] lg:gap-16 lg:pt-24 lg:pb-28"
	>
		<div
			class="flex max-w-[600px] flex-col items-start max-lg:mx-auto max-lg:items-center max-lg:text-center"
		>
			<h1 class="hero-title font-semibold tracking-tight text-balance text-text">
				{info.heroTitle || HERO_TITLE}
			</h1>
			<p class="mt-5 max-w-[52ch] text-md text-pretty text-muted md:text-[18px] md:leading-7">
				{info.heroText || HERO_TEXT}
			</p>
			<div class="mt-8 flex w-full flex-col gap-3 sm:w-auto sm:flex-row">
				{#if info.signupOpen}
					<Button variant="primary" href="/signup" iconRight={ArrowRight} class="sm:px-5">
						Get started
					</Button>
				{:else}
					<Button variant="primary" href="/login" class="sm:px-5">Sign in</Button>
				{/if}
				{#if plans.length}
					<Button variant="secondary" href="#pricing" class="sm:px-5">See pricing</Button>
				{/if}
			</div>
		</div>
		<HeroIllustration />
	</section>

	<!-- How it works -->
	<section id="how" aria-labelledby="how-title" class="landing-section border-t border-line/70">
		<div class="landing-wrap">
			<div class="landing-head">
				<h2 id="how-title" class="landing-h2">How it works</h2>
				<p class="landing-sub">Three steps, about a minute.</p>
			</div>
			<ol class="mt-12 grid gap-8 md:grid-cols-3 md:gap-6">
				{#each STEPS as step, i (step.title)}
					<li class="relative flex flex-col gap-3 md:pr-6">
						<span
							class="flex size-10 items-center justify-center rounded-full border border-accent/40 bg-accent-soft text-md font-semibold text-accent tabular"
							aria-hidden="true"
						>
							{i + 1}
						</span>
						{#if i < STEPS.length - 1}
							<span
								class="absolute top-5 right-0 left-14 hidden h-px bg-line md:block"
								aria-hidden="true"
							></span>
						{/if}
						<h3 class="mt-1 text-md font-semibold text-text">{step.title}</h3>
						<p class="text-base text-muted">{step.text}</p>
					</li>
				{/each}
			</ol>
		</div>
	</section>

	<!-- Features -->
	<section aria-labelledby="features-title" class="landing-section bg-surface/40">
		<div class="landing-wrap">
			<div class="landing-head">
				<h2 id="features-title" class="landing-h2">Made for watching together</h2>
				<p class="landing-sub">
					Everything happens in the room, in the browser. Nothing to install.
				</p>
			</div>
			<ul class="mt-12 grid gap-4 sm:grid-cols-2 lg:grid-cols-3 lg:gap-5">
				{#each FEATURES as f (f.title)}
					<li class="flex flex-col gap-3 rounded-card border border-line bg-surface p-5 sm:p-6">
						<span
							class="flex size-10 items-center justify-center rounded-control bg-accent-soft text-accent"
							aria-hidden="true"
						>
							<f.icon size={20} strokeWidth={1.75} />
						</span>
						<h3 class="mt-1 text-md font-semibold text-text">{f.title}</h3>
						<p class="text-base text-muted">{f.text}</p>
					</li>
				{/each}
			</ul>
		</div>
	</section>

	<!-- Pricing -->
	{#if plans.length}
		<section id="pricing" aria-labelledby="pricing-title" class="landing-section">
			<div class="landing-wrap">
				<div class="landing-head">
					<h2 id="pricing-title" class="landing-h2">Pricing</h2>
					<p class="landing-sub">Pay for one period at a time. Nothing renews by itself.</p>
				</div>
				<PlanGrid {plans} class="mt-12">
					{#snippet card(plan)}
						<PlanCard {plan} action={cardAction(plan)} href={signupHref} />
					{/snippet}
				</PlanGrid>
			</div>
		</section>
	{/if}

	<!-- Demo -->
	{#if info.demo}
		<section
			aria-labelledby="demo-title"
			class="landing-wrap pb-20 md:pb-28"
			class:pt-20={!plans.length}
		>
			<div
				class="flex flex-col items-center gap-5 rounded-card border border-accent/30 bg-accent-soft px-6 py-8 text-center md:flex-row md:justify-between md:px-10 md:text-left"
			>
				<div>
					<h2 id="demo-title" class="text-lg font-semibold text-text">Try it before you choose</h2>
					<p class="mt-1 text-base text-muted">
						A demo room with one film, ready to play. Bring a friend and see the sync.
					</p>
				</div>
				<Button variant="primary" href={demoHref} iconRight={ArrowRight} class="max-md:w-full">
					Try the demo
				</Button>
			</div>
		</section>
	{/if}

	<!-- Questions -->
	<section aria-labelledby="faq-title" class="landing-section border-t border-line/70">
		<div class="landing-wrap grid gap-10 lg:grid-cols-[minmax(0,1fr)_minmax(0,1.6fr)] lg:gap-16">
			<div class="landing-head landing-head-start">
				<h2 id="faq-title" class="landing-h2">Questions</h2>
				{#if info.contact}
					<p class="landing-sub">
						Something else? Ask
						{#if contactLink}
							<a href={contactLink} class="text-info underline-offset-2 hover:underline">
								{info.contact}
							</a>
						{:else}
							<span class="text-text">{info.contact}</span>
						{/if}
					</p>
				{/if}
			</div>
			<div class="divide-y divide-line border-y border-line">
				{#each questions as item (item.q)}
					<details class="faq group">
						<summary
							class="flex cursor-pointer list-none items-center justify-between gap-4 rounded-control py-4 text-md font-medium text-text"
						>
							<h3>{item.q}</h3>
							<ChevronDown
								size={18}
								strokeWidth={1.75}
								class="shrink-0 text-muted transition-transform duration-150 group-open:rotate-180"
								aria-hidden="true"
							/>
						</summary>
						<p class="max-w-[64ch] pb-5 text-base text-muted">{item.a}</p>
					</details>
				{/each}
			</div>
		</div>
	</section>

	<!-- Open source -->
	{#if info.showGithub}
		<section aria-labelledby="oss-title" class="border-t border-line/70 bg-surface/40">
			<div
				class="landing-wrap flex flex-col items-center gap-5 py-12 text-center md:flex-row md:justify-between md:text-left"
			>
				<div>
					<h2 id="oss-title" class="text-md font-semibold text-text">Sameframe is open source.</h2>
					<p class="mt-1 text-base text-muted">Run it on your own server for free.</p>
				</div>
				<Button
					variant="secondary"
					href={info.githubUrl}
					target="_blank"
					rel="noopener"
					class="max-md:w-full"
				>
					<span class="inline-flex items-center gap-2">
						<svg viewBox="0 0 16 16" class="size-4" fill="currentColor" aria-hidden="true">
							<path
								d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0 0 16 8c0-4.42-3.58-8-8-8z"
							/>
						</svg>
						View on GitHub
					</span>
				</Button>
			</div>
		</section>
	{/if}
</main>

<footer class="border-t border-line/70">
	<div
		class="landing-wrap flex flex-col gap-4 py-8 text-sm text-muted sm:flex-row sm:items-center sm:justify-between"
	>
		<div class="flex min-w-0 flex-col gap-1">
			<span class="font-semibold text-text">{info.siteName}</span>
			{#if info.contact}
				{#if contactLink}
					<a href={contactLink} class="break-words hover:text-text">{info.contact}</a>
				{:else}
					<span class="break-words">{info.contact}</span>
				{/if}
			{/if}
		</div>
		{#if info.hasTerms || info.hasPrivacy}
			<nav aria-label="Legal" class="flex gap-5">
				{#if info.hasTerms}<a href="/terms" class="hover:text-text">Terms</a>{/if}
				{#if info.hasPrivacy}<a href="/privacy" class="hover:text-text">Privacy</a>{/if}
			</nav>
		{/if}
	</div>
</footer>

<style>
	.landing-wrap {
		width: 100%;
		max-width: 1200px;
		margin-inline: auto;
		padding-inline: max(20px, env(safe-area-inset-left));
	}
	@media (min-width: 640px) {
		.landing-wrap {
			padding-inline: 32px;
		}
	}
	.landing-section {
		padding-block: 80px;
		scroll-margin-top: 56px;
	}
	@media (min-width: 768px) {
		.landing-section {
			padding-block: 112px;
			scroll-margin-top: 64px;
		}
	}
	.landing-head {
		max-width: 560px;
		margin-inline: auto;
		text-align: center;
	}
	.landing-h2 {
		font-size: 28px;
		line-height: 36px;
		font-weight: 600;
		letter-spacing: -0.015em;
		color: var(--text);
	}
	@media (min-width: 768px) {
		.landing-h2 {
			font-size: 32px;
			line-height: 40px;
		}
	}
	@media (min-width: 1024px) {
		.landing-head-start {
			margin-inline: 0;
			text-align: left;
		}
	}
	.landing-sub {
		margin-top: 12px;
		font-size: 16px;
		line-height: 24px;
		color: var(--muted);
	}
	.hero-title {
		font-size: clamp(34px, 6.4vw, 56px);
		line-height: 1.08;
		letter-spacing: -0.025em;
	}
	.landing-link {
		align-items: center;
		height: 36px;
		padding-inline: 12px;
		border-radius: var(--radius-control);
		font-weight: 500;
		color: var(--muted);
		transition:
			color 150ms ease-out,
			background-color 150ms ease-out;
	}
	.landing-link:not(.hidden) {
		display: inline-flex;
	}
	.landing-link:hover {
		color: var(--text);
		background: var(--surface-2);
	}
	.faq summary::-webkit-details-marker {
		display: none;
	}
	.faq summary:focus-visible {
		outline-offset: 4px;
	}
</style>
