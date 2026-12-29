<script lang="ts" module>
	/**
	 * - `tile`: 16:9 camera / avatar tile of someone in the call (desktop strip)
	 * - `chip`: small, dimmed — someone watching but not in the call (desktop strip)
	 * - `mini`: the collapsed strip's small avatar
	 * - `round`: the phone strip's 56 px round tile
	 * - `bubble`: floating over the picture (landscape / full screen), not interactive
	 */
	export type TileVariant = 'tile' | 'chip' | 'mini' | 'round' | 'bubble';
</script>

<script lang="ts">
	/** One person in the people strip (DESIGN §8.2); a click opens their panel. */
	import MicOff from '@lucide/svelte/icons/mic-off';
	import TriangleAlert from '@lucide/svelte/icons/triangle-alert';
	import { Avatar, Popover, Spinner } from '#lib/ui';
	import type { Person } from '#lib/call/people.ts';
	import type { RoomStore } from '#lib/room/room.svelte.ts';
	import CallVideo from './CallVideo.svelte';
	import PersonPanel from './PersonPanel.svelte';

	type Props = { store: RoomStore; person: Person; variant: TileVariant; sheet?: boolean };
	let { store, person: p, variant, sheet = false }: Props = $props();

	let open = $state(false);
	const label = $derived(p.self ? 'You' : p.user.name);
	const muted = $derived(p.inCall && !p.audio);
	const describe = $derived(
		[
			p.self ? `${p.user.name} (you)` : p.user.name,
			p.user.guest && 'guest',
			!p.inCall
				? 'not in the call'
				: p.link === 'failed'
					? 'couldn’t connect'
					: p.link === 'connecting'
						? 'connecting'
						: 'in the call',
			muted && 'microphone off',
			p.speaking && 'speaking'
		]
			.filter(Boolean)
			.join(', ')
	);
</script>

{#snippet face(avatar: 'xs' | 'sm' | 'md' | 'lg' | 'xl')}
	{#if p.stream}
		<CallVideo stream={p.stream} mirror={p.self} />
	{:else}
		<span class="flex size-full items-center justify-center">
			<Avatar name={p.user.name} color={p.user.avatarColor} size={avatar} decorative />
		</span>
	{/if}
{/snippet}

{#snippet guestTag()}
	{#if p.user.guest}
		<span class="rounded-full bg-surface-3 px-1.5 text-[11px] leading-4 text-muted">Guest</span>
	{/if}
{/snippet}

{#snippet micBadge(cls: string)}
	{#if muted}
		<span
			class={['absolute flex items-center justify-center rounded-full bg-black/75 text-white', cls]}
			aria-hidden="true"
			data-testid="tile-muted"
		>
			<MicOff size={11} strokeWidth={2.25} />
		</span>
	{/if}
{/snippet}

{#snippet body(props: Record<string, unknown>)}
	{#if variant === 'tile'}
		<button
			{...props}
			type="button"
			class={[
				'relative block aspect-video w-full overflow-hidden rounded-card bg-surface-2 text-left ring-2 transition-shadow duration-150',
				p.speaking ? 'ring-ok' : 'ring-transparent'
			]}
			aria-label={describe}
			data-testid="person-tile"
			data-user={p.user.name}
			data-speaking={p.speaking}
			data-muted={muted}
			data-video={!!p.stream}
			data-link={p.link ?? 'none'}
		>
			{@render face('lg')}
			<span
				class="absolute bottom-1.5 left-1.5 inline-flex max-w-[calc(100%-12px)] items-center gap-1 rounded-full bg-black/65 px-2 py-0.5 text-xs font-medium text-white"
			>
				{#if muted}<MicOff size={12} strokeWidth={2.25} aria-hidden="true" />{/if}
				<span class="truncate">{label}</span>
				{#if p.user.guest}<span class="shrink-0 font-normal text-white/75">Guest</span>{/if}
			</span>
			{#if p.link === 'connecting'}
				<span class="absolute top-1.5 right-1.5 rounded-full bg-black/60 p-1 text-white">
					<Spinner size={12} label="Connecting" />
				</span>
			{:else if p.link === 'failed'}
				<span
					class="absolute inset-0 flex flex-col items-center justify-center gap-1 bg-black/70 text-center text-xs font-medium text-white"
				>
					<TriangleAlert size={16} strokeWidth={2} class="text-warn" aria-hidden="true" />
					Couldn’t connect · Retry
				</span>
			{/if}
		</button>
	{:else if variant === 'chip'}
		<button
			{...props}
			type="button"
			class="flex w-16 flex-col items-center gap-1 rounded-control px-1 py-1.5 opacity-60 transition-opacity duration-150 hover:bg-surface-2 hover:opacity-100"
			aria-label={describe}
			data-testid="person-chip"
			data-user={p.user.name}
		>
			<Avatar name={p.user.name} color={p.user.avatarColor} size="md" decorative />
			<span class="w-full truncate text-center text-xs text-muted">{label}</span>
			{@render guestTag()}
		</button>
	{:else if variant === 'mini'}
		<button
			{...props}
			type="button"
			class={[
				'relative size-8 shrink-0 rounded-full ring-2 ring-offset-1 ring-offset-surface transition-shadow duration-150',
				p.speaking ? 'ring-ok' : 'ring-transparent',
				!p.inCall && 'opacity-50'
			]}
			aria-label={describe}
			data-testid="person-mini"
			data-user={p.user.name}
		>
			<span class="block size-full overflow-hidden rounded-full bg-surface-2">
				{@render face('md')}
			</span>
			{@render micBadge('-right-1 -bottom-1 size-4')}
		</button>
	{:else if variant === 'round'}
		<button
			{...props}
			type="button"
			class={['flex w-14 shrink-0 flex-col items-center gap-1', !p.inCall && 'opacity-55']}
			aria-label={describe}
			data-testid="person-round"
			data-user={p.user.name}
			data-speaking={p.speaking}
			data-muted={muted}
		>
			<span
				class={[
					'relative size-14 rounded-full ring-2 transition-shadow duration-150',
					p.speaking ? 'ring-ok' : p.inCall ? 'ring-line' : 'ring-transparent'
				]}
			>
				<span class="block size-full overflow-hidden rounded-full bg-surface-2">
					{@render face('lg')}
				</span>
				{@render micBadge('right-0 bottom-0 size-5')}
				{#if p.link === 'connecting'}
					<span class="absolute -top-0.5 -right-0.5 rounded-full bg-surface p-0.5">
						<Spinner size={12} label="Connecting" />
					</span>
				{:else if p.link === 'failed'}
					<span class="absolute -top-0.5 -right-0.5 rounded-full bg-surface p-0.5 text-warn">
						<TriangleAlert size={12} strokeWidth={2.25} aria-hidden="true" />
					</span>
				{/if}
			</span>
			<span class="w-full truncate text-center text-xs text-muted">{label}</span>
			{@render guestTag()}
		</button>
	{:else}
		<span
			class={[
				'relative block size-11 shrink-0 rounded-full shadow-float ring-2 transition-shadow duration-150',
				p.speaking ? 'ring-[var(--media-ok)]' : 'ring-white/25'
			]}
			role="img"
			aria-label={describe}
			title={label}
			data-testid="person-bubble"
			data-user={p.user.name}
		>
			<span class="block size-full overflow-hidden rounded-full bg-black/60">
				{@render face('md')}
			</span>
			{@render micBadge('-right-0.5 -bottom-0.5 size-4')}
		</span>
	{/if}
{/snippet}

{#if variant === 'bubble'}
	{@render body({})}
{:else}
	<Popover
		bind:open
		label={p.self ? `${p.user.name} (you)` : p.user.name}
		hideLabel={sheet || variant === 'round'}
		sheet={sheet || variant === 'round'}
		side="left"
		align="start"
	>
		{#snippet trigger(props)}
			{@render body(props)}
		{/snippet}
		<PersonPanel
			{store}
			person={p}
			large={sheet || variant === 'round'}
			onDone={() => (open = false)}
		/>
	</Popover>
{/if}
