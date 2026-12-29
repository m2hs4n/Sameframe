<script lang="ts">
	/**
	 * People tab (DESIGN §6.5, §8.2): online members (owner → moderators → members), status dots,
	 * who is in the call, clickable permission glyphs (control / queue / chat / call), a ⋯ menu
	 * with every moderation action, and the Banned list.
	 */
	import ChevronRight from '@lucide/svelte/icons/chevron-right';
	import Crown from '@lucide/svelte/icons/crown';
	import Gamepad2 from '@lucide/svelte/icons/gamepad-2';
	import ListPlus from '@lucide/svelte/icons/list-plus';
	import MessageSquare from '@lucide/svelte/icons/message-square';
	import Mic from '@lucide/svelte/icons/mic';
	import MicOff from '@lucide/svelte/icons/mic-off';
	import Phone from '@lucide/svelte/icons/phone';
	import Shield from '@lucide/svelte/icons/shield';
	import type { LucideIcon } from '@lucide/svelte';
	import type { Member, PermName } from '#lib/api';
	import { Avatar, Badge, Button, Menu, Tooltip } from '#lib/ui';
	import { PERM_LABEL, sortMembers } from '#lib/room/perms.ts';
	import type { RoomStore } from '#lib/room/room.svelte.ts';
	import { canEditPerms, memberActions, togglePerm } from './member-actions.svelte';

	type Props = { store: RoomStore; class?: string };
	let { store, class: klass = '' }: Props = $props();

	const members = $derived(sortMembers(store.members));
	const me = $derived(store.self);
	/** userId → their call session (mic state). */
	const inCall = $derived(new Map(store.call.peers.map((p) => [p.user.id, p])));

	const ALL_GLYPHS: { perm: PermName; icon: LucideIcon }[] = [
		{ perm: 'control', icon: Gamepad2 },
		{ perm: 'queue', icon: ListPlus },
		{ perm: 'chat', icon: MessageSquare },
		{ perm: 'call', icon: Mic }
	];
	// Nothing to allow where the room has no calls, or a demo's fixed queue.
	const GLYPHS = $derived(
		ALL_GLYPHS.filter(
			(g) => (g.perm !== 'call' || store.callsAvailable) && (g.perm !== 'queue' || !store.demo)
		)
	);

	const STATUS: Record<Member['status'], { cls: string; label: string }> = {
		ready: { cls: 'bg-ok', label: 'Ready' },
		buffering: { cls: 'bg-warn', label: 'Buffering' },
		error: { cls: 'bg-danger', label: 'Can’t play this media' },
		idle: { cls: 'bg-faint/60', label: 'Idle' }
	};

	let bansOpen = $state(false);
</script>

<div
	class={['flex min-h-0 flex-col overflow-y-auto overscroll-contain p-2', klass]}
	data-testid="people-panel"
>
	<ul class="flex flex-col">
		{#each members as m (m.user.id)}
			{@const items = memberActions(store, m)}
			{@const editable = canEditPerms(store, m)}
			{@const call = inCall.get(m.user.id)}
			{@const st = STATUS[m.status]}
			<li
				class="flex min-h-14 items-center gap-3 rounded-control px-2 py-1.5 hover:bg-surface-2"
				data-testid="member-row"
				data-user={m.user.name}
			>
				<span class="relative shrink-0">
					<Avatar name={m.user.name} color={m.user.avatarColor} size="lg" decorative />
					<span
						class={[
							'absolute -right-0.5 -bottom-0.5 size-3 rounded-full ring-2 ring-surface',
							st.cls
						]}
						title={st.label}
						aria-hidden="true"
					></span>
				</span>
				<div class="min-w-0 flex-1">
					<p class="flex items-center gap-1.5">
						<span class="truncate font-medium">{m.user.name}</span>
						{#if m.user.id === me?.userId}<span class="shrink-0 text-sm text-faint">you</span>{/if}
						{#if call}
							{@const CallIcon = call.audio ? Phone : MicOff}
							<span
								class="inline-flex shrink-0 items-center text-ok"
								title={call.audio ? 'In the call' : 'In the call, microphone off'}
								data-testid="in-call"
							>
								<CallIcon size={13} strokeWidth={2} aria-hidden="true" />
								<span class="sr-only">
									{call.audio ? 'In the call' : 'In the call, microphone off'}
								</span>
							</span>
						{/if}
					</p>
					<p class="mt-0.5 flex items-center gap-1.5">
						{#if m.role === 'owner'}<Badge tone="accent" icon={Crown}>Owner</Badge>
						{:else if m.role === 'moderator'}<Badge tone="info" icon={Shield}>Moderator</Badge>{/if}
						{#if m.isAdmin}<Badge>Admin</Badge>{/if}
						{#if m.user.guest}<Badge>Guest</Badge>{/if}
						<span class="sr-only">Status: {st.label}</span>
						{#if m.connections > 1}<span class="text-xs text-faint">
								{m.connections} devices
							</span>{/if}
					</p>
				</div>

				<span class="flex shrink-0 items-center" aria-label="Permissions">
					{#each GLYPHS as g (g.perm)}
						{@const on = m.perms[g.perm]}
						{@const label = `${PERM_LABEL[g.perm]}: ${on ? 'allowed' : 'not allowed'}`}
						<Tooltip text={editable ? `${label} — click to ${on ? 'revoke' : 'allow'}` : label}>
							{#snippet children(props)}
								<button
									{...props}
									type="button"
									disabled={!editable}
									aria-pressed={on}
									aria-label="{PERM_LABEL[g.perm]} for {m.user.name}"
									data-perm={g.perm}
									data-on={on}
									class={[
										'relative inline-flex size-8 items-center justify-center rounded-control disabled:cursor-default',
										on ? 'text-text' : 'text-faint',
										editable && 'hover:bg-surface-3'
									]}
									onclick={() => togglePerm(store, m, g.perm)}
								>
									<g.icon size={16} strokeWidth={1.75} aria-hidden="true" />
									{#if !on}
										<span
											class="pointer-events-none absolute h-[1.5px] w-5 rotate-[-45deg] rounded bg-current"
											aria-hidden="true"
										></span>
									{/if}
								</button>
							{/snippet}
						</Tooltip>
					{/each}
				</span>

				{#if items.length}
					<Menu {items} label="Actions for {m.user.name}" />
				{:else}
					<span class="w-9 sm:w-8" aria-hidden="true"></span>
				{/if}
			</li>
		{/each}
	</ul>

	{#if store.privileged}
		<div class="mt-3 border-t border-line pt-2">
			<button
				type="button"
				class="flex h-10 w-full items-center gap-2 rounded-control px-2 text-sm font-medium text-muted hover:bg-surface-2"
				aria-expanded={bansOpen}
				onclick={() => (bansOpen = !bansOpen)}
			>
				<ChevronRight
					size={16}
					class={['transition-transform duration-150', bansOpen && 'rotate-90']}
					aria-hidden="true"
				/>
				Banned
				<span class="text-faint tabular">{store.bans.length}</span>
			</button>
			{#if bansOpen}
				{#if store.bans.length === 0}
					<p class="px-3 py-2 text-sm text-faint">Nobody is banned.</p>
				{:else}
					<ul class="flex flex-col" data-testid="ban-list">
						{#each store.bans as b (b.id)}
							<li class="flex items-center gap-3 px-2 py-1.5">
								<Avatar name={b.name} color={b.avatarColor} size="md" decorative />
								<span class="flex-1 truncate">{b.name}</span>
								<Button size="sm" onclick={() => store.unban(b.id)}>Unban</Button>
							</li>
						{/each}
					</ul>
				{/if}
			{/if}
		</div>
	{/if}
</div>
