<script lang="ts">
	import { site } from '#lib/site.svelte.ts';
	import { replaceState } from '$app/navigation';
	import { page } from '$app/state';
	import Activity from '@lucide/svelte/icons/activity';
	import Ticket from '@lucide/svelte/icons/ticket';
	import Users from '@lucide/svelte/icons/users';
	import { TabPanel, Tabs, type TabItem } from '#lib/ui';
	import PageHeader from '#lib/components/PageHeader.svelte';
	import InvitesTab from '#lib/components/admin/InvitesTab.svelte';
	import SystemTab from '#lib/components/admin/SystemTab.svelte';
	import UsersTab from '#lib/components/admin/UsersTab.svelte';

	type Tab = 'users' | 'invites' | 'system';
	const TABS: TabItem<Tab>[] = [
		{ value: 'users', label: 'Users', icon: Users },
		{ value: 'invites', label: 'Invites', icon: Ticket },
		{ value: 'system', label: 'System', icon: Activity }
	];

	const initial = page.url.searchParams.get('tab');
	let tab = $state<Tab>(initial === 'invites' || initial === 'system' ? initial : 'users');

	function onTab(v: Tab) {
		const url = new URL(page.url.href);
		if (v === 'users') url.searchParams.delete('tab');
		else url.searchParams.set('tab', v);
		void replaceState(url, page.state);
	}
</script>

<svelte:head><title>{site.title('Admin')}</title></svelte:head>

<PageHeader title="Admin" description="Accounts, invite links and server health." />

<Tabs bind:value={tab} items={TABS} label="Admin sections" class="mt-5" onValueChange={onTab}>
	<TabPanel value="users" class="pt-5"><UsersTab /></TabPanel>
	<TabPanel value="invites" class="pt-5"><InvitesTab /></TabPanel>
	<TabPanel value="system" class="pt-5"><SystemTab /></TabPanel>
</Tabs>
