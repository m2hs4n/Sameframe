<script lang="ts">
	import type { Snippet } from 'svelte';
	import { page } from '$app/state';
	import { session } from '#lib/session.svelte.ts';
	import { site } from '#lib/site.svelte.ts';
	import { isActive, navItems } from './nav';
	import UserMenu from './UserMenu.svelte';
	import Wordmark from './Wordmark.svelte';

	let { children }: { children: Snippet } = $props();

	const items = $derived(navItems((cap) => session.can(cap), site.production));
	const path = $derived(page.url.pathname);
</script>

<a
	href="#main"
	class="sr-only z-50 rounded-control bg-accent px-3 py-2 text-accent-ink focus:not-sr-only focus:fixed focus:top-2 focus:left-2"
>
	Skip to content
</a>

<header
	class="sticky top-0 z-30 border-b border-line bg-bg/85 pt-safe backdrop-blur-md supports-[not(backdrop-filter:blur(1px))]:bg-bg"
>
	<div class="mx-auto flex h-12 max-w-[1248px] items-center gap-6 px-safe md:h-14">
		<div class="flex flex-1 items-center gap-8 pl-4 md:pl-6">
			<Wordmark href="/" size="md" />
			<nav aria-label="Main" class="hidden md:block">
				<ul class="flex items-center gap-1">
					{#each items as item (item.href)}
						{@const active = isActive(item.href, path)}
						<li>
							<a
								href={item.href}
								aria-current={active ? 'page' : undefined}
								class={[
									'inline-flex h-9 items-center gap-2 rounded-control px-3 text-base font-medium transition-colors duration-150',
									active
										? 'bg-surface-2 text-text'
										: 'text-muted hover:bg-surface-2 hover:text-text'
								]}
							>
								<item.icon size={16} strokeWidth={1.75} aria-hidden="true" />
								{item.label}
							</a>
						</li>
					{/each}
				</ul>
			</nav>
		</div>
		<div class="pr-2.5 md:pr-4">
			<UserMenu />
		</div>
	</div>
</header>

<main id="main" class="mx-auto w-full max-w-[1248px] px-4 pt-5 pb-28 md:px-6 md:pt-8 md:pb-16">
	{@render children()}
</main>

<!-- Phone: bottom tab bar (safe-area padded). -->
<nav
	aria-label="Main"
	class="app-bottom-nav fixed inset-x-0 bottom-0 z-30 border-t border-line bg-surface/95 pb-safe backdrop-blur-md md:hidden"
>
	<ul class="mx-auto flex h-14 max-w-lg items-stretch px-safe">
		{#each items as item (item.href)}
			{@const active = isActive(item.href, path)}
			<li class="flex-1">
				<a
					href={item.href}
					aria-current={active ? 'page' : undefined}
					class={[
						'flex h-full flex-col items-center justify-center gap-0.5 text-xs font-medium transition-colors duration-150',
						active ? 'text-accent' : 'text-muted hover:text-text'
					]}
				>
					<item.icon size={20} strokeWidth={active ? 2 : 1.75} aria-hidden="true" />
					{item.label}
				</a>
			</li>
		{/each}
	</ul>
</nav>

<style>
	@media (max-width: 767.98px) {
		:global(:root:has(.app-bottom-nav)) {
			--toast-offset: calc(56px + 12px);
		}
	}
</style>
