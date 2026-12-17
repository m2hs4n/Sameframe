<script lang="ts">
	/**
	 * Picks a subtitle language: search over common languages (by tag, own name or English
	 * name), any BCP 47 tag typed by hand, or "No language". `value` is the tag or null.
	 */
	import X from '@lucide/svelte/icons/x';
	import { Input } from '#lib/ui';
	import { englishName, LANGUAGE_TAG_RE, nativeName, searchLanguages } from './lang';

	type Props = { value: string | null; id?: string; invalid?: boolean };
	let { value = $bindable(null), id, invalid = false }: Props = $props();

	let query = $state('');
	let focused = $state(false);
	const options = $derived(searchLanguages(query, 6));
	const current = $derived(
		value ? `${nativeName(value) ?? value} · ${englishName(value) ?? value} (${value})` : null
	);

	function pick(tag: string | null) {
		value = tag;
		query = '';
	}

	function onkeydown(e: KeyboardEvent) {
		if (e.key !== 'Enter') return;
		e.preventDefault();
		const typed = query.trim();
		if (
			LANGUAGE_TAG_RE.test(typed) &&
			!options.some((o) => o.tag.toLowerCase() === typed.toLowerCase())
		)
			pick(typed);
		else if (options[0]) pick(options[0].tag);
	}
</script>

<div class="flex flex-col gap-2">
	<div class="flex min-h-9 items-center gap-2 rounded-control bg-surface-2 px-3 py-1.5 text-base">
		<span class="min-w-0 flex-1 truncate" dir="auto" data-testid="language-value">
			{current ?? 'No language'}
		</span>
		{#if value}
			<button
				type="button"
				class="-mr-1 rounded-[6px] p-1 text-muted hover:bg-surface-3 hover:text-text"
				aria-label="No language"
				onclick={() => pick(null)}
			>
				<X size={14} strokeWidth={2} aria-hidden="true" />
			</button>
		{/if}
	</div>
	<Input
		{id}
		{invalid}
		size="sm"
		bind:value={query}
		placeholder="Search, or type a tag such as fa or pt-BR"
		autocomplete="off"
		aria-label="Search languages"
		onfocus={() => (focused = true)}
		onblur={() => setTimeout(() => (focused = false), 150)}
		{onkeydown}
	/>
	{#if focused || query}
		<ul
			class="flex max-h-48 flex-col overflow-y-auto rounded-control border border-line p-1"
			role="listbox"
			aria-label="Languages"
		>
			{#each options as o (o.tag)}
				<li role="option" aria-selected={value === o.tag}>
					<button
						type="button"
						class="flex h-9 w-full items-center gap-2 rounded-[6px] px-2 text-left text-base hover:bg-surface-2"
						onmousedown={(e) => e.preventDefault()}
						onclick={() => pick(o.tag)}
					>
						<span class="truncate" dir="auto" lang={o.tag}>{o.own}</span>
						<span class="truncate text-sm text-muted">{o.english}</span>
						<span class="ml-auto font-mono text-xs text-faint">{o.tag}</span>
					</button>
				</li>
			{:else}
				<li class="px-2 py-1.5 text-sm text-muted">
					No match. Type a language tag such as <span class="font-mono">fa</span> and press Enter.
				</li>
			{/each}
		</ul>
	{/if}
</div>
