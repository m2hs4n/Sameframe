<script lang="ts">
	/** Full-page states that replace the room (DESIGN §6.7). The socket does not reconnect. */
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';
	import Ban from '@lucide/svelte/icons/ban';
	import DoorOpen from '@lucide/svelte/icons/door-open';
	import Lock from '@lucide/svelte/icons/lock';
	import LogIn from '@lucide/svelte/icons/log-in';
	import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
	import CirclePause from '@lucide/svelte/icons/circle-pause';
	import CreditCard from '@lucide/svelte/icons/credit-card';
	import SearchX from '@lucide/svelte/icons/search-x';
	import UserPlus from '@lucide/svelte/icons/user-plus';
	import Users from '@lucide/svelte/icons/users';
	import { Button, EmptyState } from '#lib/ui';
	import { PLANS_HREF } from '#lib/plan-required.ts';
	import { goneActions } from '#lib/room/gone.ts';
	import type { GoneReason } from '#lib/room/room.svelte.ts';
	import { site } from '#lib/site.svelte.ts';

	type Props = {
		reason: GoneReason;
		onRejoin: () => void;
		/** The visitor came in as a guest: nothing else in the app is open to them. */
		guest?: boolean;
		/** The visitor owns the room. */
		owner?: boolean;
		capacity?: number | null;
	};
	let { reason, onRejoin, guest = false, owner = false, capacity = null }: Props = $props();

	const COPY = $derived<
		Record<GoneReason, { title: string; description?: string; icon: typeof Ban }>
	>({
		full: {
			title: `This room is full${capacity ? ` (${capacity} of ${capacity})` : ''}.`,
			description: 'Try again when somebody has left.',
			icon: Users
		},
		suspended: owner
			? {
					title: 'This room is paused until you renew your plan.',
					description: 'Nothing was deleted. The room opens again as soon as you have a plan.',
					icon: CirclePause
				}
			: {
					title: 'This room is paused until its owner renews their plan.',
					description: 'Nothing was deleted. Ask the owner when it opens again.',
					icon: CirclePause
				},
		plan_required: {
			title: 'You need a plan to enter this room.',
			icon: CreditCard
		},
		no_access: {
			title: 'You can’t enter this room.',
			description: 'You came in as a guest, which only opens the room of your link.',
			icon: Lock
		},
		left: { title: 'You left the room.', icon: DoorOpen },
		left_for_good: {
			title: 'You left the room.',
			description: 'To come back, open the link you were given again.',
			icon: DoorOpen
		},
		kick: {
			title: 'You were removed from this room.',
			description: 'You can join again.',
			icon: DoorOpen
		},
		ban: { title: 'You are banned from this room.', icon: Ban },
		guest_access_off: {
			title: 'The link you came in with no longer works.',
			description: 'The owner switched it off or made a new one. Ask them for the current link.',
			icon: DoorOpen
		},
		room_deleted: {
			title: 'This room no longer exists.',
			description: 'The owner deleted it.',
			icon: SearchX
		},
		not_found: {
			title: 'This room no longer exists.',
			description: 'Check the link, or ask for a new one.',
			icon: SearchX
		},
		locked: {
			title: 'This room is locked.',
			description: 'Only people who joined before can come in.',
			icon: Lock
		},
		account_disabled: {
			title: 'Your account was disabled.',
			description: 'Ask an administrator.',
			icon: Ban
		},
		signed_out: {
			title: 'You were signed out.',
			description: 'Sign in again to rejoin.',
			icon: LogIn
		},
		too_many_connections: {
			title: 'This room is open in too many tabs',
			description:
				'You opened this room in more than 8 tabs or devices, so the oldest one was disconnected.',
			icon: DoorOpen
		}
	});
	// A reason this build doesn't know yet (newer server) falls back to the plain kick copy.
	const known = $derived(Object.hasOwn(COPY, reason));
	const c = $derived(known ? COPY[reason] : COPY.kick);
	const actions = $derived(
		goneActions(known ? reason : 'kick', {
			guest,
			owner,
			canSignUp: site.production && site.info.signupOpen
		})
	);
	// Being removed deletes a guest: only the link leads back (PRODUCTION §3.3).
	const description = $derived(
		guest && (reason === 'kick' || reason === 'signed_out' || !known)
			? 'To come back, open the link you were given again.'
			: c.description
	);
	const here = $derived(typeof location !== 'undefined' ? location.pathname : '/');
</script>

<main
	class="flex min-h-dvh items-center justify-center p-6"
	data-testid="room-gone"
	data-reason={reason}
>
	<EmptyState icon={c.icon} title={c.title} {description} class="w-full max-w-md">
		{#if actions.rejoin}
			<Button variant="primary" icon={RotateCcw} onclick={onRejoin}>{actions.rejoin}</Button>
		{/if}
		{#if actions.plans}
			<Button variant="primary" icon={CreditCard} href={PLANS_HREF}>See plans</Button>
		{/if}
		{#if actions.signIn}
			<Button variant="primary" icon={LogIn} href="/login?next={encodeURIComponent(here)}">
				Sign in
			</Button>
		{/if}
		{#if actions.signUp}
			<Button icon={UserPlus} href="/signup">Create an account</Button>
		{/if}
		{#if actions.rooms}<Button href="/" icon={ArrowLeft}>Back to rooms</Button>{/if}
	</EmptyState>
</main>
