<script lang="ts">
	/**
	 * Queue tab (DESIGN §6.5): now-playing card, then the list. With `queue`: drag to reorder
	 * (handle; works with touch and keyboard), Play now / Move to top / Remove per item, Skip and
	 * Clear in the header, and an inline add field.
	 */
	import ArrowUpToLine from '@lucide/svelte/icons/arrow-up-to-line';
	import GripVertical from '@lucide/svelte/icons/grip-vertical';
	import ListX from '@lucide/svelte/icons/list-x';
	import ListVideo from '@lucide/svelte/icons/list-video';
	import Play from '@lucide/svelte/icons/play';
	import SkipForward from '@lucide/svelte/icons/skip-forward';
	import Square from '@lucide/svelte/icons/square';
	import Trash2 from '@lucide/svelte/icons/trash-2';
	import type { Media } from '#lib/api';
	import { Badge, Button, ConfirmDialog, EmptyState, Menu, type MenuEntry } from '#lib/ui';
	import { plural } from '#lib/format.ts';
	import type { RoomStore } from '#lib/room/room.svelte.ts';
	import AddMedia from './AddMedia.svelte';
	import MediaThumb, { SOURCE_LABEL } from './MediaThumb.svelte';

	type Props = { store: RoomStore; onLibrary: () => void; class?: string };
	let { store, onLibrary, class: klass = '' }: Props = $props();

	const reason = $derived(store.lockReason('queue'));
	const canEdit = $derived(!reason);
	const now = $derived(store.playback.media);

	/* ---- drag to reorder ------------------------------------------------------------- */

	let list = $state<HTMLUListElement | null>(null);
	let dragId = $state<string | null>(null);
	let dragTo = $state(0);

	const order = $derived.by(() => {
		const q = store.queue;
		if (!dragId) return q;
		const from = q.findIndex((m) => m.id === dragId);
		if (from < 0) return q;
		const next = [...q];
		const [item] = next.splice(from, 1);
		next.splice(dragTo, 0, item);
		return next;
	});

	function startDrag(e: PointerEvent, item: Media) {
		if (!canEdit || e.button !== 0) return;
		e.preventDefault();
		(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
		dragId = item.id;
		dragTo = store.queue.findIndex((m) => m.id === item.id);
	}

	function moveDrag(e: PointerEvent) {
		if (!dragId || !list) return;
		const rows = [...list.querySelectorAll<HTMLElement>('[data-qrow]')].filter(
			(r) => r.dataset.qrow !== dragId
		);
		let idx = 0;
		for (const r of rows) {
			const b = r.getBoundingClientRect();
			if (e.clientY > b.top + b.height / 2) idx++;
		}
		dragTo = idx;
	}

	function endDrag() {
		if (!dragId) return;
		const id = dragId;
		const to = dragTo;
		dragId = null;
		store.moveItem(id, to);
	}

	function keyMove(e: KeyboardEvent, item: Media, index: number) {
		if (!canEdit) return;
		if (e.key === 'ArrowUp' && index > 0) {
			e.preventDefault();
			store.moveItem(item.id, index - 1);
		} else if (e.key === 'ArrowDown' && index < store.queue.length - 1) {
			e.preventDefault();
			store.moveItem(item.id, index + 1);
		}
	}

	function itemMenu(item: Media, index: number): MenuEntry[] {
		return [
			{ label: 'Play now', icon: Play, onSelect: () => store.playItem(item.id) },
			index > 0 && {
				label: 'Move to top',
				icon: ArrowUpToLine,
				onSelect: () => store.moveItem(item.id, 0)
			},
			{ separator: true },
			{ label: 'Remove', icon: Trash2, danger: true, onSelect: () => store.removeItem(item.id) }
		].filter(Boolean) as MenuEntry[];
	}

	let clearOpen = $state(false);
</script>

<div
	class={['flex min-h-0 flex-col overflow-y-auto overscroll-contain', klass]}
	data-testid="queue-panel"
>
	<div class="flex flex-col gap-4 p-3">
		{#if !store.demo}<AddMedia {store} variant="stacked" {onLibrary} />{/if}

		<!-- Now playing -->
		<section aria-labelledby="np-h">
			<h2 id="np-h" class="mb-2 text-xs font-medium tracking-wide text-faint uppercase">
				Now playing
			</h2>
			{#if now}
				<div
					class="flex items-center gap-3 rounded-card border border-line bg-surface-2 p-2.5"
					data-testid="now-playing"
				>
					<MediaThumb
						thumbnail={now.thumbnail}
						kind={now.kind}
						duration={now.duration}
						class="w-24"
					/>
					<div class="min-w-0 flex-1">
						<p class="truncate font-medium" title={now.title}>{now.title}</p>
						<p class="mt-0.5 flex items-center gap-1.5 text-sm text-muted">
							<Badge size="sm">{SOURCE_LABEL[now.source]}</Badge>
							<span class="truncate">added by {now.addedBy.name}</span>
						</p>
					</div>
					{#if !store.demo}<Button
							variant="ghost"
							size="sm"
							icon={Square}
							aria-label="Stop playback"
							tooltip={reason ? null : 'Stop (keeps the queue)'}
							disabledReason={reason}
							onclick={() => store.stop()}
						/>{/if}
				</div>
			{:else}
				<p class="rounded-card border border-dashed border-line p-3 text-sm text-muted">
					Nothing playing.
				</p>
			{/if}
		</section>

		<!-- Up next (a demo room plays one fixed film) -->
		{#if !store.demo}
			<section aria-labelledby="q-h">
				<div class="mb-2 flex items-center gap-1">
					<h2 id="q-h" class="flex-1 text-xs font-medium tracking-wide text-faint uppercase">
						Up next{#if store.queue.length}<span class="ml-1.5 normal-case tabular">
								· {store.queue.length}
							</span>{/if}
					</h2>
					<Button
						size="sm"
						variant="ghost"
						iconRight={SkipForward}
						disabledReason={reason}
						disabled={!now && store.queue.length === 0}
						onclick={() => store.skip()}
					>
						Skip
					</Button>
					<Button
						size="sm"
						variant="ghost"
						icon={ListX}
						disabledReason={reason}
						disabled={store.queue.length === 0}
						onclick={() => (clearOpen = true)}
					>
						Clear
					</Button>
				</div>

				{#if store.queue.length === 0}
					<EmptyState compact icon={ListVideo} title="Queue is empty." />
				{:else}
					<ul bind:this={list} class="flex flex-col gap-1" data-testid="queue-list">
						{#each order as item, i (item.id)}
							<li
								data-qrow={item.id}
								data-testid="queue-item"
								class={[
									'group flex items-center gap-2 rounded-control p-1.5 pr-1',
									dragId === item.id ? 'z-10 bg-surface-3 shadow-float' : 'hover:bg-surface-2'
								]}
							>
								{#if canEdit}
									<button
										type="button"
										class="flex h-11 w-6 shrink-0 cursor-grab touch-none items-center justify-center rounded text-faint hover:text-muted active:cursor-grabbing"
										aria-label="Reorder {item.title} (use arrow keys)"
										onpointerdown={(e) => startDrag(e, item)}
										onpointermove={moveDrag}
										onpointerup={endDrag}
										onpointercancel={() => (dragId = null)}
										onkeydown={(e) => keyMove(e, item, i)}
									>
										<GripVertical size={16} strokeWidth={1.75} aria-hidden="true" />
									</button>
								{:else}
									<span class="w-1"></span>
								{/if}
								<MediaThumb
									thumbnail={item.thumbnail}
									kind={item.kind}
									duration={item.duration}
									class="w-20"
								/>
								<div class="min-w-0 flex-1">
									<p class="truncate text-base font-medium" title={item.title}>{item.title}</p>
									<p class="truncate text-sm text-muted">
										{SOURCE_LABEL[item.source]} · added by {item.addedBy.name}
									</p>
								</div>
								{#if canEdit}
									<Menu items={itemMenu(item, i)} label="Options for {item.title}" />
								{/if}
							</li>
						{/each}
					</ul>
				{/if}
			</section>
		{/if}
	</div>
</div>

<ConfirmDialog
	bind:open={clearOpen}
	title="Clear the queue?"
	message="{plural(store.queue.length, 'item')} will be removed. What’s playing now keeps playing."
	confirmLabel="Clear queue"
	onConfirm={() => store.clearQueue()}
/>
