<script lang="ts">
	import { goto } from '$app/navigation';
	import ChevronRight from '@lucide/svelte/icons/chevron-right';
	import Ellipsis from '@lucide/svelte/icons/ellipsis';
	import Folder from '@lucide/svelte/icons/folder';
	import Library from '@lucide/svelte/icons/library';
	import type { Folder as FolderT } from '#lib/api';
	import { Menu, type MenuTriggerProps } from '#lib/ui';

	/**
	 * `Library / Movies / 2024`. On phones it collapses to `… / Parent / Current`, the
	 * hidden ancestors living in the `…` menu (DESIGN §5.4).
	 */
	type Props = { crumbs: FolderT[]; class?: string };
	let { crumbs, class: klass = '' }: Props = $props();

	const href = (id: string | null) => (id ? `/library/${encodeURIComponent(id)}` : '/library');
	const all = $derived([{ id: null as string | null, name: 'Library' }, ...crumbs]);
	// Phone: the last two levels stay visible; the rest fold into "…".
	const hidden = $derived(all.length > 2 ? all.slice(0, all.length - 2) : []);
	const linkClass =
		'inline-flex h-9 min-w-0 items-center gap-1.5 rounded-control px-2 text-muted transition-colors duration-150 hover:bg-surface-2 hover:text-text sm:h-8';
</script>

<nav aria-label="Folder path" class={['min-w-0', klass]}>
	<ol class="flex min-w-0 items-center text-base">
		{#if hidden.length}
			<li class="flex shrink-0 items-center sm:hidden">
				<Menu
					label="Parent folders"
					align="start"
					items={hidden.map((c) => ({
						label: c.name,
						icon: c.id ? Folder : Library,
						onSelect: () => void goto(href(c.id))
					}))}
				>
					{#snippet trigger(props: MenuTriggerProps)}
						<button {...props} type="button" class={linkClass} aria-label="Show parent folders">
							<Ellipsis size={16} strokeWidth={1.75} aria-hidden="true" />
						</button>
					{/snippet}
				</Menu>
				<ChevronRight size={14} strokeWidth={1.75} class="shrink-0 text-faint" aria-hidden="true" />
			</li>
		{/if}
		{#each all as c, i (c.id ?? 'root')}
			{@const last = i === all.length - 1}
			{@const folded = i < hidden.length}
			<li
				class={[
					'items-center',
					folded ? 'hidden sm:flex' : 'flex',
					last ? 'min-w-0 shrink' : 'max-w-[40%] min-w-0 shrink-[2] sm:max-w-56'
				]}
			>
				{#if last}
					<span
						aria-current="page"
						class="inline-flex h-9 min-w-0 items-center gap-1.5 px-2 text-lg font-semibold text-text sm:text-xl"
					>
						{#if c.id === null}<Library
								size={16}
								strokeWidth={1.75}
								class="shrink-0"
								aria-hidden="true"
							/>{/if}
						<span class="truncate" title={c.name}>{c.name}</span>
					</span>
				{:else}
					<a href={href(c.id)} class={linkClass} title={c.name}>
						{#if c.id === null}<Library
								size={16}
								strokeWidth={1.75}
								class="shrink-0"
								aria-hidden="true"
							/>{/if}
						<span class="truncate">{c.name}</span>
					</a>
					<ChevronRight
						size={14}
						strokeWidth={1.75}
						class="shrink-0 text-faint"
						aria-hidden="true"
					/>
				{/if}
			</li>
		{/each}
	</ol>
</nav>
