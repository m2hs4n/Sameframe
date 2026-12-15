<script lang="ts">
	import Copy from '@lucide/svelte/icons/copy';
	import Plus from '@lucide/svelte/icons/plus';
	import Ticket from '@lucide/svelte/icons/ticket';
	import Trash2 from '@lucide/svelte/icons/trash-2';
	import { admin, errorMessage, type Invite } from '#lib/api';
	import { copyText } from '#lib/clipboard.ts';
	import {
		Badge,
		Button,
		ConfirmDialog,
		EmptyState,
		ErrorState,
		Skeleton,
		Time,
		clock,
		toast
	} from '#lib/ui';
	import NewInviteModal from './NewInviteModal.svelte';
	import { CAPABILITIES } from './perms';

	let invites = $state<Invite[] | null>(null);
	let loadError = $state<string | null>(null);

	async function load() {
		loadError = null;
		try {
			invites = await admin.listInvites();
		} catch (e) {
			loadError = errorMessage(e);
		}
	}
	$effect(() => {
		void load();
	});

	type Status = 'active' | 'expired' | 'used';
	function status(i: Invite, now: number): Status {
		if (i.uses >= i.maxUses) return 'used';
		if (i.expiresAt <= now) return 'expired';
		return 'active';
	}

	const sorted = $derived(
		invites
			? [...invites].sort(
					(a, b) =>
						Number(status(a, clock.now) !== 'active') - Number(status(b, clock.now) !== 'active') ||
						b.createdAt - a.createdAt
				)
			: []
	);

	function perms(i: Invite) {
		const on = CAPABILITIES.filter((c) => i[c.key]).map((c) => c.label);
		return on.length ? on.join(' · ') : 'Watch only';
	}

	async function copy(i: Invite) {
		if (await copyText(admin.inviteLink(i.code))) toast.success('Invite link copied');
		else toast.error('Couldn’t copy the link.');
	}

	let newOpen = $state(false);
	let revokeOpen = $state(false);
	let target = $state<Invite | null>(null);

	async function revoke() {
		if (!target) return;
		const code = target.code;
		await admin.revokeInvite(code);
		if (invites) invites = invites.filter((i) => i.code !== code);
		toast.success('Invite revoked');
	}
</script>

<div class="flex flex-col gap-4">
	<div class="flex flex-wrap items-center justify-between gap-3">
		<p class="text-base text-muted">
			Invite links let people choose their own username and password.
		</p>
		<Button variant="primary" icon={Plus} onclick={() => (newOpen = true)}>New invite</Button>
	</div>

	{#if loadError}
		<ErrorState title="Couldn’t load invites" message={loadError} onRetry={load} />
	{:else if !invites}
		<div class="flex flex-col gap-2" aria-busy="true" aria-label="Loading invites">
			{#each [0, 1, 2] as i (i)}
				<div class="flex items-center gap-4 rounded-card border border-line bg-surface p-4">
					<Skeleton class="h-4 w-32" />
					<Skeleton class="h-4 w-16" />
					<div class="flex-1"></div>
					<Skeleton class="h-8 w-20" rounded="control" />
				</div>
			{/each}
		</div>
	{:else if sorted.length === 0}
		<EmptyState icon={Ticket} title="No invites yet. Create one and send the link to a friend.">
			<Button variant="primary" icon={Plus} onclick={() => (newOpen = true)}>New invite</Button>
		</EmptyState>
	{:else}
		<ul class="divide-y divide-line overflow-hidden rounded-card border border-line bg-surface">
			{#each sorted as inv (inv.code)}
				{@const st = status(inv, clock.now)}
				<li class="flex flex-col gap-3 p-4 sm:flex-row sm:items-center sm:gap-4">
					<div class="flex min-w-0 flex-1 items-start gap-2">
						<div class="flex min-w-0 flex-1 flex-col gap-1">
							<div class="flex min-w-0 flex-wrap items-center gap-2">
								<code
									class={[
										'truncate font-mono text-sm',
										st === 'active' ? 'text-text' : 'text-faint line-through'
									]}
								>
									/invite/{inv.code}
								</code>
								{#if st === 'expired'}<Badge tone="neutral">Expired</Badge>{/if}
								{#if st === 'used'}<Badge tone="neutral">Used up</Badge>{/if}
							</div>
							<p class="truncate text-sm text-muted">{perms(inv)}</p>
						</div>
						<div class="-mt-1.5 -mr-1.5 sm:hidden">{@render remove(inv, st)}</div>
					</div>
					<div class="flex items-center gap-4 text-sm text-muted sm:w-60 sm:shrink-0">
						<span class="tabular" aria-label="{inv.uses} of {inv.maxUses} uses">
							<span class="text-text">{inv.uses} / {inv.maxUses}</span> used
						</span>
						<span class="truncate">
							{#if st === 'expired'}Expired{:else}Expires{/if}
							<Time ts={inv.expiresAt} />
						</span>
					</div>
					<div class="flex shrink-0 items-center gap-2 sm:w-36 sm:justify-end">
						{#if st === 'active'}
							<Button size="sm" icon={Copy} onclick={() => copy(inv)} class="max-sm:flex-1">
								Copy link
							</Button>
						{/if}
						<div class="max-sm:hidden">{@render remove(inv, st)}</div>
					</div>
				</li>
			{/each}
		</ul>
	{/if}
</div>

{#snippet remove(inv: Invite, st: Status)}
	<Button
		size="sm"
		variant="ghost"
		icon={Trash2}
		aria-label={st === 'active' ? `Revoke invite ${inv.code}` : `Remove invite ${inv.code}`}
		tooltip={st === 'active' ? 'Revoke' : 'Remove'}
		onclick={() => {
			target = inv;
			revokeOpen = true;
		}}
	/>
{/snippet}

<NewInviteModal bind:open={newOpen} oncreated={(i) => (invites = [i, ...(invites ?? [])])} />
<ConfirmDialog
	bind:open={revokeOpen}
	title="Revoke invite {target?.code ?? ''}?"
	message="The link stops working. Accounts already created with it are kept."
	confirmLabel="Revoke invite"
	onConfirm={revoke}
/>
