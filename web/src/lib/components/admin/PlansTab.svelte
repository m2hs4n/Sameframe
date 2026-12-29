<script lang="ts">
	/** Plans (PRODUCTION §12.5): what is for sale. */
	import EyeOff from '@lucide/svelte/icons/eye-off';
	import Eye from '@lucide/svelte/icons/eye';
	import Pencil from '@lucide/svelte/icons/pencil';
	import Plus from '@lucide/svelte/icons/plus';
	import Tag from '@lucide/svelte/icons/tag';
	import Trash2 from '@lucide/svelte/icons/trash-2';
	import { admin, errorMessage, isApiError, type Plan } from '#lib/api';
	import {
		Badge,
		Button,
		ConfirmDialog,
		EmptyState,
		ErrorState,
		Menu,
		Skeleton,
		toast,
		type MenuEntry
	} from '#lib/ui';
	import { extrasText } from '#lib/admin/plan-form.ts';
	import { formatPlanPrice, formatStorageMb } from '#lib/billing/price.ts';
	import { site } from '#lib/site.svelte.ts';
	import PlanFormModal from './PlanFormModal.svelte';

	let plans = $state<Plan[] | null>(null);
	let loadError = $state<string | null>(null);

	async function load() {
		loadError = null;
		try {
			plans = await admin.listPlans();
		} catch (e) {
			loadError = errorMessage(e);
		}
	}
	$effect(() => {
		void load();
	});

	const sorted = $derived(
		[...(plans ?? [])].sort((a, b) => a.sort - b.sort || a.priceMinor - b.priceMinor)
	);

	/** The list again (a highlight moves between plans) and the public plan list. */
	function changed() {
		void load();
		void site.reload();
	}

	let formOpen = $state(false);
	let editing = $state<Plan | null>(null);
	let deleteOpen = $state(false);
	let inUseOpen = $state(false);
	let target = $state<Plan | null>(null);

	function edit(p: Plan | null) {
		editing = p;
		formOpen = true;
	}

	async function setVisible(p: Plan, visible: boolean) {
		await admin.updatePlan(p.id, { visible });
		toast.success(visible ? `“${p.name}” is for sale` : `“${p.name}” is hidden`);
		changed();
	}

	function askDelete(p: Plan) {
		target = p;
		if (p.subscribers) inUseOpen = true;
		else deleteOpen = true;
	}

	async function remove() {
		const p = target;
		if (!p) return;
		try {
			await admin.deletePlan(p.id);
		} catch (e) {
			// Somebody subscribed since the list was read.
			if (isApiError(e) && e.status === 409) {
				setTimeout(() => (inUseOpen = true), 0);
				void load();
				return;
			}
			throw e;
		}
		toast.success(`Deleted “${p.name}”`);
		changed();
	}

	function menuFor(p: Plan): MenuEntry[] {
		return [
			{ label: 'Edit', icon: Pencil, onSelect: () => edit(p) },
			{
				label: p.visible ? 'Hide' : 'Show',
				icon: p.visible ? EyeOff : Eye,
				onSelect: () =>
					void setVisible(p, !p.visible).catch((e: unknown) => toast.error(errorMessage(e)))
			},
			{ separator: true },
			{ label: 'Delete', icon: Trash2, danger: true, onSelect: () => askDelete(p) }
		];
	}

	const people = (n: number) => (n === 1 ? '1 person' : `${n} people`);
</script>

<div class="flex flex-col gap-4">
	<div class="flex flex-wrap items-center justify-between gap-3">
		<p class="text-base text-muted">
			What people can buy. Changes never touch what somebody already bought.
		</p>
		<Button variant="primary" icon={Plus} onclick={() => edit(null)}>New plan</Button>
	</div>

	{#if loadError}
		<ErrorState title="Couldn’t load the plans" message={loadError} onRetry={load} />
	{:else if !plans}
		<div class="flex flex-col gap-2" aria-busy="true" aria-label="Loading plans">
			{#each [0, 1, 2] as i (i)}
				<div class="flex items-center gap-4 rounded-card border border-line bg-surface p-4">
					<Skeleton class="h-4 w-32" /><Skeleton class="h-4 w-24" />
					<div class="flex-1"></div>
					<Skeleton class="h-4 w-16" />
				</div>
			{/each}
		</div>
	{:else if sorted.length === 0}
		<EmptyState
			icon={Tag}
			title="No plans yet."
			description="Until there is one, new accounts can only watch the demo."
		>
			<Button variant="primary" icon={Plus} onclick={() => edit(null)}>New plan</Button>
		</EmptyState>
	{:else}
		<div class="hidden overflow-x-auto rounded-card border border-line bg-surface lg:block">
			<table class="w-full text-left text-base">
				<thead class="border-b border-line text-sm text-muted">
					<tr>
						{#each ['Plan', 'Price', 'Storage', 'People', 'Rooms', 'Extras', 'Subscribers', 'Visible'] as h (h)}
							<th scope="col" class="px-3 py-2.5 font-medium first:pl-4">{h}</th>
						{/each}
						<th scope="col" class="px-2"><span class="sr-only">Actions</span></th>
					</tr>
				</thead>
				<tbody class="divide-y divide-line">
					{#each sorted as p (p.id)}
						<tr class="transition-colors duration-150 hover:bg-surface-2/50">
							<th scope="row" class="max-w-56 px-3 py-3 pl-4 font-medium">
								<span class="flex items-center gap-2">
									<button
										type="button"
										class="truncate text-left hover:underline"
										onclick={() => edit(p)}
									>
										{p.name}
									</button>
									{#if p.highlight}<Badge tone="accent">Most popular</Badge>{/if}
								</span>
							</th>
							<td class="px-3 py-3 whitespace-nowrap tabular">{formatPlanPrice(p)}</td>
							<td class="px-3 py-3 whitespace-nowrap tabular">{formatStorageMb(p.storageMb)}</td>
							<td class="px-3 py-3 tabular">{p.maxViewers}</td>
							<td class="px-3 py-3 tabular">{p.maxRooms}</td>
							<td class="px-3 py-3 text-sm text-muted">{extrasText(p)}</td>
							<td class="px-3 py-3 tabular">{p.subscribers ?? 0}</td>
							<td class="px-3 py-3">{@render visibility(p)}</td>
							<td class="px-2 py-3 text-right">
								<Menu items={menuFor(p)} label="Actions for {p.name}" />
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>

		<ul class="flex flex-col gap-3 lg:hidden">
			{#each sorted as p (p.id)}
				<li class="rounded-card border border-line bg-surface p-4">
					<div class="flex items-start gap-3">
						<div class="min-w-0 flex-1">
							<p class="flex flex-wrap items-center gap-2">
								<span class="font-medium break-words">{p.name}</span>
								{#if p.highlight}<Badge tone="accent">Most popular</Badge>{/if}
								{#if !p.visible}<Badge>Hidden</Badge>{/if}
							</p>
							<p class="mt-0.5 text-base tabular">{formatPlanPrice(p)}</p>
						</div>
						<Menu items={menuFor(p)} label="Actions for {p.name}" />
					</div>
					<p class="mt-2 text-sm text-muted">
						{formatStorageMb(p.storageMb)} · {people(p.maxViewers)} ·
						{p.maxRooms === 1 ? '1 room' : `${p.maxRooms} rooms`}
					</p>
					{#if p.downloads || p.calls || p.publicLinks}
						<p class="mt-0.5 text-sm text-muted">{extrasText(p)}</p>
					{/if}
					<p class="mt-2 text-sm">
						{p.subscribers === 1 ? '1 subscriber' : `${p.subscribers ?? 0} subscribers`}
					</p>
				</li>
			{/each}
		</ul>
	{/if}
</div>

{#snippet visibility(p: Plan)}
	{#if p.visible}<Badge tone="ok">Visible</Badge>{:else}<Badge>Hidden</Badge>{/if}
{/snippet}

<PlanFormModal bind:open={formOpen} plan={editing} plans={plans ?? []} onsaved={changed} />
<ConfirmDialog
	bind:open={deleteOpen}
	title="Delete “{target?.name ?? ''}”?"
	message="Past orders and codes keep its name; unused codes for it stop working. This can’t be undone."
	confirmLabel="Delete plan"
	onConfirm={remove}
/>
<ConfirmDialog
	bind:open={inUseOpen}
	danger={false}
	title="“{target?.name ?? ''}” is in use"
	message={target?.visible
		? 'People have this plan right now, so it can’t be deleted. Hide it instead: nobody can buy it any more, and those who have it keep it until it ends.'
		: 'People have this plan right now, so it can’t be deleted. It is already hidden; you can delete it once their plans have ended.'}
	confirmLabel={target?.visible ? 'Hide it instead' : 'OK'}
	onConfirm={() => (target?.visible ? setVisible(target, false) : undefined)}
/>
