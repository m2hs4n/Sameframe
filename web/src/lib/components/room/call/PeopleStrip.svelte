<script lang="ts">
	/**
	 * The people strip and call bar (DESIGN §8.2).
	 *
	 * - `side` (desktop sidebar, tablet): tiles of the callers (camera or avatar), then the people
	 *   only watching, smaller and dimmed; at most 40 % of the sidebar's height (it scrolls), or
	 *   collapsed to one row of small avatars. The call bar sits under it.
	 * - `phone`: one horizontally scrolling row of round tiles with the call bar as a pill at its
	 *   right end; a tap opens the person in a sheet.
	 */
	import { buildPeople } from '#lib/call/people.ts';
	import type { RoomStore } from '#lib/room/room.svelte.ts';
	import CallBar from './CallBar.svelte';
	import CallStatus from './CallStatus.svelte';
	import PersonTile from './PersonTile.svelte';

	type Props = { store: RoomStore; variant: 'side' | 'phone' };
	let { store, variant }: Props = $props();

	const call = $derived(store.call);
	const people = $derived(
		buildPeople({
			members: store.members,
			peers: call.peers,
			selfUserId: store.self?.userId ?? null,
			selfPeerId: call.selfPeerId,
			selfActive: call.active,
			selfAudio: call.audio,
			selfVideo: call.video,
			preview: call.preview,
			links: call.links,
			speaking: call.speaking
		})
	);
	const callers = $derived(people.filter((p) => p.inCall));
	const watchers = $derived(people.filter((p) => !p.inCall));

	const KEY = 'sameframe.strip.collapsed';
	let collapsed = $state(read());
	function read() {
		try {
			return localStorage.getItem(KEY) === '1';
		} catch {
			return false;
		}
	}
	function toggleCollapsed() {
		collapsed = !collapsed;
		try {
			localStorage.setItem(KEY, collapsed ? '1' : '0');
		} catch {
			/* storage unavailable */
		}
	}
</script>

{#if variant === 'side'}
	<section
		class="flex shrink-0 flex-col border-b border-line"
		aria-label="People and call"
		data-testid="people-strip"
		data-collapsed={collapsed}
	>
		{#if collapsed}
			<ul class="flex items-center gap-2.5 overflow-x-auto px-3 pt-3 pb-1.5" aria-label="People">
				{#each people as p (p.user.id)}
					<li class="flex"><PersonTile {store} person={p} variant="mini" /></li>
				{/each}
			</ul>
		{:else}
			<div class="max-h-[40cqh] overflow-y-auto overscroll-contain px-2.5 pt-2.5 pb-1">
				{#if callers.length}
					<ul
						class={[
							'grid gap-2',
							callers.length > 6
								? 'grid-cols-[repeat(auto-fill,minmax(100px,1fr))]'
								: 'grid-cols-[repeat(auto-fill,minmax(150px,1fr))]'
						]}
						aria-label="In the call"
					>
						{#each callers as p (p.user.id)}
							<li><PersonTile {store} person={p} variant="tile" /></li>
						{/each}
					</ul>
				{/if}
				{#if watchers.length}
					<ul
						class={['flex flex-wrap gap-0.5', callers.length && 'mt-1.5']}
						aria-label={callers.length ? 'Watching' : 'People'}
					>
						{#each watchers as p (p.user.id)}
							<li><PersonTile {store} person={p} variant="chip" /></li>
						{/each}
					</ul>
				{/if}
			</div>
		{/if}
		<div class="flex flex-col gap-2 px-3 pt-2 pb-2.5">
			<CallBar {store} {collapsed} onCollapse={toggleCollapsed} />
			{#if store.callsAvailable}<CallStatus {store} />{/if}
		</div>
	</section>
{:else}
	<section
		class="flex shrink-0 flex-col border-b border-line bg-surface"
		aria-label="People and call"
		data-testid="people-strip"
	>
		<div class="flex items-center gap-2 py-2 pr-2">
			<ul
				class="flex min-w-0 flex-1 [scrollbar-width:none] gap-2.5 overflow-x-auto [mask-image:linear-gradient(to_right,black_calc(100%-20px),transparent)] py-0.5 pr-5 pl-2.5"
				aria-label="People"
			>
				{#each people as p (p.user.id)}
					<li class="flex"><PersonTile {store} person={p} variant="round" /></li>
				{/each}
			</ul>
			{#if store.callsAvailable}
				<div class="shrink-0"><CallBar {store} compact /></div>
			{/if}
		</div>
		{#if store.callsAvailable}<CallStatus {store} class="px-3 pb-2" />{/if}
	</section>
{/if}
