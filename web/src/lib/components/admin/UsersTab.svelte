<script lang="ts">
	import Ban from '@lucide/svelte/icons/ban';
	import CircleCheck from '@lucide/svelte/icons/circle-check';
	import CreditCard from '@lucide/svelte/icons/credit-card';
	import KeyRound from '@lucide/svelte/icons/key-round';
	import Pencil from '@lucide/svelte/icons/pencil';
	import Search from '@lucide/svelte/icons/search';
	import Trash2 from '@lucide/svelte/icons/trash-2';
	import UserPlus from '@lucide/svelte/icons/user-plus';
	import UsersIcon from '@lucide/svelte/icons/users';
	import { admin, errorMessage, type AdminUser, type CapabilityFlag } from '#lib/api';
	import {
		Avatar,
		Badge,
		Button,
		ConfirmDialog,
		EmptyState,
		ErrorState,
		Input,
		Menu,
		Skeleton,
		Switch,
		Time,
		toast
	} from '#lib/ui';
	import { session } from '#lib/session.svelte.ts';
	import { planCell } from '#lib/admin/grant.ts';
	import { formatBytes } from '#lib/format.ts';
	import { site } from '#lib/site.svelte.ts';
	import SetPlanModal from './SetPlanModal.svelte';
	import { CAPABILITIES, capabilityChange } from './perms';
	import ResetPasswordModal from './ResetPasswordModal.svelte';
	import UserFormModal from './UserFormModal.svelte';

	let users = $state<AdminUser[] | null>(null);
	let loadError = $state<string | null>(null);
	let query = $state('');

	async function load() {
		loadError = null;
		try {
			users = await admin.listUsers();
		} catch (e) {
			loadError = errorMessage(e);
		}
	}
	$effect(() => {
		void load();
	});

	const meId = $derived(session.user?.id);
	const production = $derived(site.production);
	const filtered = $derived.by(() => {
		if (!users) return [];
		const q = query.trim().toLowerCase();
		const list = q
			? users.filter(
					(u) =>
						u.username.toLowerCase().includes(q) ||
						u.displayName.toLowerCase().includes(q) ||
						(production && !!u.email?.toLowerCase().includes(q))
				)
			: users;
		// Admins first, then by name; disabled accounts last.
		return [...list].sort(
			(a, b) =>
				Number(a.disabled) - Number(b.disabled) ||
				Number(b.role === 'admin') - Number(a.role === 'admin') ||
				a.displayName.localeCompare(b.displayName)
		);
	});

	function replace(u: AdminUser) {
		if (users) users = users.map((x) => (x.id === u.id ? u : x));
		if (u.id === meId) session.set(u);
	}

	async function patch(
		user: AdminUser,
		changes: Partial<AdminUser>,
		message: string,
		undo?: Partial<AdminUser>
	) {
		const before = user;
		replace({ ...user, ...changes });
		try {
			const updated = await admin.updateUser(user.id, changes);
			replace(updated);
			toast.success(
				message,
				undo ? { action: { label: 'Undo', onClick: () => void revert(updated, undo) } } : {}
			);
		} catch (e) {
			replace(before);
			toast.error(errorMessage(e));
		}
	}

	async function revert(user: AdminUser, changes: Partial<AdminUser>) {
		try {
			replace(await admin.updateUser(user.id, changes));
		} catch (e) {
			toast.error(errorMessage(e));
		}
	}

	function toggle(user: AdminUser, key: CapabilityFlag, on: boolean) {
		void patch(user, { [key]: on }, capabilityChange(user.displayName, key, on), { [key]: !on });
	}

	function setDisabled(user: AdminUser, disabled: boolean) {
		void patch(
			user,
			{ disabled },
			disabled
				? `${user.displayName} is disabled and signed out`
				: `${user.displayName} is enabled`,
			{ disabled: !disabled }
		);
	}

	let formOpen = $state(false);
	let editing = $state<AdminUser | null>(null);
	let planOpen = $state(false);
	let resetOpen = $state(false);
	let deleteOpen = $state(false);
	let target = $state<AdminUser | null>(null);

	function menuFor(u: AdminUser) {
		const self = u.id === meId;
		return [
			{
				label: 'Edit',
				icon: Pencil,
				onSelect: () => {
					editing = u;
					formOpen = true;
				}
			},
			...(production && u.role !== 'admin'
				? [
						{
							label: 'Set plan…',
							icon: CreditCard,
							onSelect: () => {
								target = u;
								planOpen = true;
							}
						}
					]
				: []),
			{
				label: 'Reset password',
				icon: KeyRound,
				onSelect: () => {
					target = u;
					resetOpen = true;
				}
			},
			u.disabled
				? { label: 'Enable', icon: CircleCheck, onSelect: () => setDisabled(u, false) }
				: {
						label: 'Disable',
						icon: Ban,
						disabled: self,
						hint: self ? 'That’s you' : undefined,
						onSelect: () => setDisabled(u, true)
					},
			{ separator: true as const },
			{
				label: 'Delete',
				icon: Trash2,
				danger: true,
				disabled: self,
				hint: self ? 'That’s you' : undefined,
				onSelect: () => {
					target = u;
					deleteOpen = true;
				}
			}
		];
	}

	async function confirmDelete() {
		if (!target) return;
		const t = target;
		await admin.deleteUser(t.id);
		if (users) users = users.filter((u) => u.id !== t.id);
		toast.success(`Deleted ${t.displayName}`);
	}
</script>

<div class="flex flex-col gap-4">
	<div class="flex flex-wrap items-center gap-2">
		<Input
			bind:value={query}
			icon={Search}
			type="search"
			placeholder="Search people"
			aria-label="Search people"
			class="min-w-0 flex-1 sm:max-w-xs"
		/>
		<div class="flex-1 max-sm:hidden"></div>
		<Button
			variant="primary"
			icon={UserPlus}
			onclick={() => {
				editing = null;
				formOpen = true;
			}}
		>
			New user
		</Button>
	</div>

	{#if loadError}
		<ErrorState title="Couldn’t load people" message={loadError} onRetry={load} />
	{:else if !users}
		<div class="flex flex-col gap-2" aria-busy="true" aria-label="Loading people">
			{#each [0, 1, 2, 3] as i (i)}
				<div class="flex items-center gap-3 rounded-card border border-line bg-surface p-4">
					<Skeleton class="size-10" rounded="full" />
					<div class="flex flex-1 flex-col gap-2">
						<Skeleton class="h-4 w-40" />
						<Skeleton class="h-3 w-24" />
					</div>
				</div>
			{/each}
		</div>
	{:else if filtered.length === 0}
		<EmptyState
			icon={UsersIcon}
			title={query ? `No one matches “${query.trim()}”.` : 'No accounts yet.'}
			compact={!!query}
		/>
	{:else}
		<!-- Desktop: table -->
		<div class="hidden overflow-hidden rounded-card border border-line bg-surface lg:block">
			<table class="w-full table-fixed text-left">
				<colgroup>
					{#if production}
						<col class="w-[28%]" /><col class="w-[25%]" /><col class="w-[18%]" /><col
							class="w-[11%]"
						/>
					{:else}
						<col class="w-[30%]" />
						{#each CAPABILITIES as c (c.key)}<col class="w-[12%]" />{/each}
					{/if}
					<col class="w-[14%]" />
					<col class="w-14" />
				</colgroup>
				<thead class="border-b border-line text-sm text-muted">
					<tr>
						<th scope="col" class="px-4 py-2.5 font-medium">Person</th>
						{#if production}
							<th scope="col" class="px-2 py-2.5 font-medium">E-mail</th>
							<th scope="col" class="px-2 py-2.5 font-medium">Plan</th>
							<th scope="col" class="px-2 py-2.5 font-medium">Storage</th>
						{:else}
							{#each CAPABILITIES as c (c.key)}
								<th scope="col" class="px-2 py-2.5 text-center font-medium">{c.label}</th>
							{/each}
						{/if}
						<th scope="col" class="px-4 py-2.5 font-medium">Last seen</th>
						<th scope="col" class="px-2 py-2.5"><span class="sr-only">Actions</span></th>
					</tr>
				</thead>
				<tbody class="divide-y divide-line">
					{#each filtered as u (u.id)}
						<tr
							class={[
								'transition-colors duration-150 hover:bg-surface-2/50',
								u.disabled && 'text-muted'
							]}
						>
							<td class="px-4 py-3">
								{@render person(u)}
							</td>
							{#if production}
								<td class="truncate px-2 py-3 text-sm" title={u.email}>{u.email ?? '–'}</td>
								<td class="px-2 py-3">{@render plan(u)}</td>
								<td class="px-2 py-3 text-sm whitespace-nowrap tabular">
									{formatBytes(u.storageBytes ?? 0)}
								</td>
							{:else if u.role === 'admin'}
								<td colspan={CAPABILITIES.length} class="px-2 py-3 text-center text-sm text-muted">
									Admins can do everything
								</td>
							{:else}
								{#each CAPABILITIES as c (c.key)}
									<td class="px-2 py-3 text-center">
										<Switch
											checked={u[c.key]}
											size="sm"
											aria-label="{c.label} — {u.displayName}"
											onCheckedChange={(on) => toggle(u, c.key, on)}
										/>
									</td>
								{/each}
							{/if}
							<td class="px-4 py-3 text-sm whitespace-nowrap text-muted">
								<Time ts={u.lastSeenAt} />
							</td>
							<td class="px-2 py-3 text-right">
								<Menu items={menuFor(u)} label="Actions for {u.displayName}" />
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>

		<!-- Phone / tablet: cards -->
		<ul class="flex flex-col gap-3 lg:hidden">
			{#each filtered as u (u.id)}
				<li class="rounded-card border border-line bg-surface">
					<div class="flex items-start gap-3 p-4 pb-3">
						<div class="min-w-0 flex-1">{@render person(u)}</div>
						<Menu items={menuFor(u)} label="Actions for {u.displayName}" />
					</div>
					<div class="border-t border-line px-4 py-2">
						{#if production}
							<dl class="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1.5 py-2 text-sm">
								<dt class="text-muted">E-mail</dt>
								<dd class="truncate">{u.email ?? '–'}</dd>
								<dt class="text-muted">Plan</dt>
								<dd>{@render plan(u)}</dd>
								<dt class="text-muted">Storage</dt>
								<dd class="tabular">{formatBytes(u.storageBytes ?? 0)}</dd>
							</dl>
						{:else if u.role === 'admin'}
							<p class="py-2 text-sm text-muted">Admins can do everything.</p>
						{:else}
							<div class="grid grid-cols-1 gap-x-6 sm:grid-cols-2">
								{#each CAPABILITIES as c (c.key)}
									<Switch
										checked={u[c.key]}
										label={c.label}
										onCheckedChange={(on) => toggle(u, c.key, on)}
									/>
								{/each}
							</div>
						{/if}
					</div>
					<p class="border-t border-line px-4 py-2.5 text-sm text-muted">
						Last seen <Time ts={u.lastSeenAt} />
					</p>
				</li>
			{/each}
		</ul>
	{/if}
</div>

{#snippet plan(u: AdminUser)}
	{@const cell = planCell(u.subscription)}
	{#if u.role === 'admin'}
		<span class="text-sm text-muted">No limits</span>
	{:else if cell}
		<p class={['truncate text-sm', !cell.active && 'text-muted']} title={cell.name}>{cell.name}</p>
		<p class={['text-sm', cell.active ? 'text-muted' : 'text-warn']}>{cell.detail}</p>
	{:else}
		<span class="text-sm text-muted">No plan</span>
	{/if}
{/snippet}

{#snippet person(u: AdminUser)}
	<div class="flex min-w-0 items-center gap-3">
		<Avatar
			name={u.displayName}
			color={u.avatarColor}
			size="lg"
			decorative
			class={u.disabled ? 'opacity-50' : ''}
		/>
		<div class="min-w-0">
			<div class="flex min-w-0 items-center gap-2">
				<span class="truncate font-medium text-text">{u.displayName}</span>
				{#if u.id === meId}<Badge>You</Badge>{/if}
			</div>
			<div class="flex min-w-0 items-center gap-2 text-sm text-muted">
				<span class="truncate">@{u.username}</span>
				{#if u.role === 'admin'}<Badge tone="accent">Admin</Badge>{/if}
				{#if u.disabled}<Badge tone="danger">Disabled</Badge>{/if}
			</div>
		</div>
	</div>
{/snippet}

<UserFormModal
	bind:open={formOpen}
	user={editing}
	onsaved={(u) =>
		(users = editing ? users!.map((x) => (x.id === u.id ? u : x)) : [...(users ?? []), u])}
/>
{#if production}<SetPlanModal bind:open={planOpen} user={target} onsaved={replace} />{/if}
<ResetPasswordModal bind:open={resetOpen} user={target} />
<ConfirmDialog
	bind:open={deleteOpen}
	title="Delete {target?.displayName ?? ''} (@{target?.username ?? ''})?"
	message={production
		? 'Their rooms, files and folders are deleted with the account. This can’t be undone.'
		: 'Their rooms are deleted; files they uploaded stay in the library. This can’t be undone.'}
	confirmLabel="Delete account"
	onConfirm={confirmDelete}
/>
