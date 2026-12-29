<script lang="ts">
	/**
	 * What opens from a person's tile (DESIGN §8.2): their volume and "Mute for me" (local only),
	 * a retry when the connection failed, and the moderation actions. On phones it is a sheet
	 * that also shows the person large. Your own tile shows your devices instead.
	 */
	import MicOff from '@lucide/svelte/icons/mic-off';
	import RefreshCw from '@lucide/svelte/icons/refresh-cw';
	import { Avatar, Badge, Button, Slider, Switch } from '#lib/ui';
	import type { Person } from '#lib/call/people.ts';
	import type { RoomStore } from '#lib/room/room.svelte.ts';
	import { memberActions } from '../member-actions.svelte';
	import CallDevices from './CallDevices.svelte';
	import CallVideo from './CallVideo.svelte';

	type Props = { store: RoomStore; person: Person; large?: boolean; onDone?: () => void };
	let { store, person: p, large = false, onDone }: Props = $props();

	const call = $derived(store.call);
	const pref = $derived(call.person(p.user.id));
	const actions = $derived(p.member ? memberActions(store, p.member) : []);

	const status = $derived.by(() => {
		if (!store.callsAvailable) return 'Watching';
		if (!p.inCall) return p.self ? 'Not in the call' : 'Watching, not in the call';
		if (p.link === 'failed') return 'Couldn’t connect';
		if (p.link === 'connecting') return 'Connecting…';
		const parts = ['In the call'];
		if (!p.audio) parts.push('microphone off');
		if (!p.video) parts.push('camera off');
		return parts.join(' · ');
	});
</script>

<div class="flex flex-col gap-3" data-testid="person-panel" data-user={p.user.name}>
	{#if large}
		<div
			class="relative flex aspect-video items-center justify-center overflow-hidden rounded-card bg-surface-2"
		>
			{#if p.stream}
				<CallVideo stream={p.stream} mirror={p.self} fit="contain" />
			{:else}
				<Avatar name={p.user.name} color={p.user.avatarColor} size="xl" decorative />
			{/if}
		</div>
	{/if}

	<div class="flex items-center gap-2.5">
		{#if !large}<Avatar name={p.user.name} color={p.user.avatarColor} size="md" decorative />{/if}
		<div class="min-w-0 flex-1">
			<p class="flex min-w-0 items-center gap-1.5 font-semibold">
				<span class="truncate">{p.self ? `${p.user.name} (you)` : p.user.name}</span>
				{#if p.user.guest}<Badge>Guest</Badge>{/if}
			</p>
			<p class="flex items-center gap-1 text-sm text-muted">
				{#if p.inCall && !p.audio}<MicOff size={13} strokeWidth={2} aria-hidden="true" />{/if}
				{status}
			</p>
		</div>
	</div>

	{#if p.link === 'failed' && p.peerId}
		<div class="flex flex-col gap-2 rounded-control border border-warn/40 bg-warn/10 p-2.5 text-sm">
			<p>
				The connection to {p.user.name} failed. Networks that block direct connections need a TURN relay
				— the admin can set one up.
			</p>
			<Button
				size="sm"
				icon={RefreshCw}
				onclick={() => {
					if (p.peerId) call.retry(p.peerId);
					onDone?.();
				}}
			>
				Try again
			</Button>
		</div>
	{/if}

	{#if p.self}
		{#if call.active}
			<CallDevices {call} />
		{/if}
	{:else if p.inCall}
		<div class="flex flex-col gap-1">
			<span class="flex items-center justify-between text-xs font-medium text-muted">
				Volume for you
				<span class="text-faint tabular">{Math.round(pref.volume * 100)}%</span>
			</span>
			<Slider
				label="Volume of {p.user.name}"
				size="sm"
				value={pref.volume}
				min={0}
				max={1}
				step={0.01}
				disabled={pref.muted}
				valueText="{Math.round(pref.volume * 100)}%"
				onValueChange={(v) => call.setPerson(p.user.id, { volume: v })}
			/>
		</div>
		<Switch
			size="sm"
			label="Mute for me"
			description="Only you stop hearing them."
			checked={pref.muted}
			onCheckedChange={(v) => call.setPerson(p.user.id, { muted: v })}
		/>
	{/if}

	{#if actions.length}
		<ul class="-mx-1 flex flex-col border-t border-line pt-2" aria-label="Moderation">
			{#each actions as a, i (i)}
				<li>
					{#if 'onSelect' in a}
						{@const Icon = a.icon}
						<button
							type="button"
							class={[
								'flex h-11 w-full items-center gap-3 rounded-[6px] px-2 text-left text-base hover:bg-surface-2 sm:h-9',
								a.danger ? 'text-danger' : 'text-text'
							]}
							onclick={() => {
								onDone?.();
								setTimeout(() => a.onSelect(), 0);
							}}
						>
							{#if Icon}<Icon size={16} strokeWidth={1.75} aria-hidden="true" />{/if}
							<span class="flex-1 truncate">{a.label}</span>
						</button>
					{:else if 'separator' in a}
						<div class="mx-1 my-1 h-px bg-line" role="separator"></div>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}
</div>
