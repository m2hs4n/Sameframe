<script lang="ts">
	import { site } from '#lib/site.svelte.ts';
	import { replaceState } from '$app/navigation';
	import { page } from '$app/state';
	import Activity from '@lucide/svelte/icons/activity';
	import Globe from '@lucide/svelte/icons/globe';
	import ReceiptText from '@lucide/svelte/icons/receipt-text';
	import Tag from '@lucide/svelte/icons/tag';
	import Ticket from '@lucide/svelte/icons/ticket';
	import TicketPercent from '@lucide/svelte/icons/ticket-percent';
	import Users from '@lucide/svelte/icons/users';
	import { SvelteSet } from 'svelte/reactivity';
	import { admin } from '#lib/api';
	import type { AdminTab, SiteGroup } from '#lib/admin/checklist.ts';
	import { pendingBadge } from '#lib/admin/orders.ts';
	import { TabPanel, Tabs, type TabItem } from '#lib/ui';
	import PageHeader from '#lib/components/PageHeader.svelte';
	import CodesTab from '#lib/components/admin/CodesTab.svelte';
	import InvitesTab from '#lib/components/admin/InvitesTab.svelte';
	import OrdersTab from '#lib/components/admin/OrdersTab.svelte';
	import PlansTab from '#lib/components/admin/PlansTab.svelte';
	import SetupChecklist from '#lib/components/admin/SetupChecklist.svelte';
	import SiteTab from '#lib/components/admin/SiteTab.svelte';
	import SystemTab from '#lib/components/admin/SystemTab.svelte';
	import UsersTab from '#lib/components/admin/UsersTab.svelte';

	/** `overview` is the production name (and place) of private mode's `system`. */
	type Tab = AdminTab | 'system';

	const production = site.production;
	let pending = $state<number | null>(null);

	const tabs = $derived<TabItem<Tab>[]>(
		production
			? [
					{ value: 'overview', label: 'Overview', icon: Activity },
					{ value: 'users', label: 'Users', icon: Users },
					{ value: 'plans', label: 'Plans', icon: Tag },
					{ value: 'orders', label: 'Orders', icon: ReceiptText, count: pendingBadge(pending) },
					{ value: 'codes', label: 'Codes', icon: TicketPercent },
					{ value: 'invites', label: 'Invites', icon: Ticket },
					{ value: 'site', label: 'Site', icon: Globe }
				]
			: [
					{ value: 'users', label: 'Users', icon: Users },
					{ value: 'invites', label: 'Invites', icon: Ticket },
					{ value: 'system', label: 'System', icon: Activity },
					{ value: 'site', label: 'Site', icon: Globe }
				]
	);
	const first: Tab = production ? 'overview' : 'users';

	function known(v: string | null): Tab {
		if (production && v === 'system') return 'overview';
		return tabs.find((t) => t.value === v)?.value ?? first;
	}
	const initial = known(page.url.searchParams.get('tab'));
	let tab = $state<Tab>(initial);
	/** The shop's tabs load when first opened and stay. */
	const visited = new SvelteSet<Tab>([initial]);
	let siteFocus = $state<SiteGroup | null>(null);

	function onTab(v: Tab) {
		visited.add(v);
		siteFocus = null;
		const url = new URL(page.url.href);
		if (v === first) url.searchParams.delete('tab');
		else url.searchParams.set('tab', v);
		void replaceState(url, page.state);
	}

	function open(v: AdminTab, group?: SiteGroup) {
		tab = v;
		onTab(v);
		siteFocus = group ?? null;
	}

	async function countPending() {
		try {
			pending = (await admin.stats()).pendingOrders ?? null;
		} catch {
			/* the badge can wait */
		}
	}
	$effect(() => {
		// The overview loads the same stats and hands them over.
		if (production && initial !== 'overview') void countPending();
	});
</script>

<svelte:head><title>{site.title('Admin')}</title></svelte:head>

<PageHeader
	title="Admin"
	description={production
		? 'Your shop, its accounts and the server.'
		: 'Accounts, invite links and server health.'}
/>

<Tabs bind:value={tab} items={tabs} label="Admin sections" class="mt-5" onValueChange={onTab}>
	{#if production}
		<TabPanel value="overview" class="pt-5">
			<!-- Built anew on every visit: the checklist shows what was just fixed elsewhere. -->
			{#if tab === 'overview'}
				<SystemTab production onstats={(s) => (pending = s.pendingOrders ?? null)}>
					{#snippet top(stats)}
						<SetupChecklist publicUrl={stats ? (stats.publicUrl ?? false) : null} onopen={open} />
					{/snippet}
				</SystemTab>
			{/if}
		</TabPanel>
	{/if}
	<TabPanel value="users" class="pt-5"><UsersTab /></TabPanel>
	{#if production}
		<TabPanel value="plans" class="pt-5">
			{#if visited.has('plans')}<PlansTab />{/if}
		</TabPanel>
		<TabPanel value="orders" class="pt-5">
			{#if visited.has('orders')}
				<OrdersTab active={tab === 'orders'} onchange={() => void countPending()} />
			{/if}
		</TabPanel>
		<TabPanel value="codes" class="pt-5">
			{#if visited.has('codes')}<CodesTab />{/if}
		</TabPanel>
	{/if}
	<TabPanel value="invites" class="pt-5"><InvitesTab /></TabPanel>
	{#if !production}<TabPanel value="system" class="pt-5"><SystemTab /></TabPanel>{/if}
	<TabPanel value="site" class="pt-5">
		{#if visited.has('site')}<SiteTab focus={siteFocus} />{/if}
	</TabPanel>
</Tabs>
