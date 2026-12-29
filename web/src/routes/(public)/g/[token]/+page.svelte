<script lang="ts">
	import { goto } from '$app/navigation';
	import Link2Off from '@lucide/svelte/icons/link-2-off';
	import Users from '@lucide/svelte/icons/users';
	import { account as accountApi, errorMessage } from '#lib/api';
	import { guestJoinFailure, seatsLine, type GuestEntry } from '#lib/guest.ts';
	import { session } from '#lib/session.svelte.ts';
	import { site } from '#lib/site.svelte.ts';
	import { Avatar, Button, Card, Field, Input } from '#lib/ui';
	import { checkDisplayName } from '#lib/validate.ts';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();

	// The page can move from the form to "full" / "dead" when joining fails.
	let override = $state<GuestEntry | null>(null);
	const entry = $derived(override ?? data.entry);

	let name = $state('');
	let touched = $state(false);
	let busy = $state(false);
	let formError = $state<string | null>(null);
	let nameEl = $state<HTMLInputElement | null>(null);
	const nameError = $derived(checkDisplayName(name));

	$effect(() => {
		nameEl?.focus();
	});

	async function join(e: SubmitEvent) {
		e.preventDefault();
		touched = true;
		formError = null;
		if (nameError || busy || entry.kind !== 'form') return;
		const room = entry.room;
		busy = true;
		try {
			const res = await accountApi.joinAsGuest(data.token, name.trim());
			session.set(res.user);
			await goto(`/room/${encodeURIComponent(res.roomId)}`, { replace: true });
		} catch (err) {
			const next = guestJoinFailure(err, room);
			if (next) override = next;
			else formError = errorMessage(err);
		} finally {
			busy = false;
		}
	}

	const loginHref = $derived(`/login?next=${encodeURIComponent(`/g/${data.token}`)}`);
</script>

<svelte:head>
	<title
		>{site.title(
			entry.kind === 'form' || entry.kind === 'full' ? entry.room.name : 'Join a room'
		)}</title
	>
</svelte:head>

{#if entry.kind === 'form' || entry.kind === 'full'}
	{@const room = entry.room}
	<Card class="w-full" padding="none">
		<div class="flex flex-col gap-4 p-5 sm:p-6">
			<div class="flex items-center gap-3">
				<Avatar name={room.owner.name} color={room.owner.avatarColor} size="md" decorative />
				<p class="min-w-0 text-sm text-muted">
					<span class="font-medium text-text">{room.owner.name}</span> invites you to watch together
				</p>
			</div>
			<div>
				<h1 class="text-lg font-semibold break-words">{room.name}</h1>
				<p class="mt-1 flex items-center gap-1.5 text-sm text-muted tabular">
					<Users size={14} strokeWidth={1.75} aria-hidden="true" />
					{seatsLine(room)}
				</p>
			</div>

			{#if entry.kind === 'full'}
				<p class="rounded-control bg-warn/12 px-3 py-2.5 text-base text-warn" role="status">
					This room is full{room.capacity != null ? ` (${room.capacity} of ${room.capacity})` : ''}.
					Try again when someone leaves.
				</p>
				<Button variant="secondary" block onclick={() => location.reload()}>Check again</Button>
			{:else}
				<form class="flex flex-col gap-4" onsubmit={join} novalidate>
					<Field
						label="Your name"
						hint="Shown to the others in the room."
						error={touched ? nameError : null}
					>
						{#snippet children(a)}
							<Input
								{...a}
								bind:ref={nameEl}
								bind:value={name}
								name="name"
								autocomplete="nickname"
								maxlength={40}
							/>
						{/snippet}
					</Field>
					{#if formError}
						<p class="rounded-control bg-danger/10 px-3 py-2 text-sm text-danger" role="alert">
							{formError}
						</p>
					{/if}
					<Button type="submit" variant="primary" block loading={busy}>Join</Button>
				</form>
			{/if}
		</div>
	</Card>
	<p class="text-center text-sm text-muted">
		Have an account? <a href={loginHref} class="font-medium text-info hover:underline">Sign in</a>
	</p>
{:else if entry.kind === 'dead'}
	<Card class="w-full">
		<div class="flex flex-col items-center gap-3 py-2 text-center">
			<span class="flex size-11 items-center justify-center rounded-full bg-surface-2 text-muted">
				<Link2Off size={20} strokeWidth={1.75} aria-hidden="true" />
			</span>
			<h1 class="text-lg font-semibold">This link no longer works</h1>
			<p class="text-base text-muted">
				The room’s owner switched it off or made a new one. Ask them for the current link.
			</p>
		</div>
	</Card>
{:else if entry.kind === 'error'}
	<Card class="w-full">
		<h1 class="text-lg font-semibold">Couldn’t open this link</h1>
		<p class="mt-2 text-base text-muted">{entry.message}</p>
		<Button class="mt-4" block onclick={() => location.reload()}>Try again</Button>
	</Card>
{/if}
