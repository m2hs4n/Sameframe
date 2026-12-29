<script lang="ts">
	/** Full-page states that replace the room (DESIGN §6.7). The socket does not reconnect. */
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';
	import Ban from '@lucide/svelte/icons/ban';
	import DoorOpen from '@lucide/svelte/icons/door-open';
	import Lock from '@lucide/svelte/icons/lock';
	import LogIn from '@lucide/svelte/icons/log-in';
	import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
	import SearchX from '@lucide/svelte/icons/search-x';
	import { Button, EmptyState } from '#lib/ui';
	import type { GoneReason } from '#lib/room/room.svelte.ts';

	type Props = { reason: GoneReason; onRejoin: () => void };
	let { reason, onRejoin }: Props = $props();

	const COPY: Record<GoneReason, { title: string; description?: string; icon: typeof Ban }> = {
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
	};
	// A reason this build doesn't know yet (newer server) falls back to the plain kick copy.
	const known = $derived(Object.hasOwn(COPY, reason));
	const c = $derived(known ? COPY[reason] : COPY.kick);
	const canRejoin = $derived(!known || reason === 'kick' || reason === 'too_many_connections');
	const here = $derived(typeof location !== 'undefined' ? location.pathname : '/');
</script>

<main
	class="flex min-h-dvh items-center justify-center p-6"
	data-testid="room-gone"
	data-reason={reason}
>
	<EmptyState icon={c.icon} title={c.title} description={c.description} class="w-full max-w-md">
		{#if canRejoin}
			<Button variant="primary" icon={RotateCcw} onclick={onRejoin}>Rejoin</Button>
		{/if}
		{#if reason === 'signed_out'}
			<Button variant="primary" icon={LogIn} href="/login?next={encodeURIComponent(here)}">
				Sign in
			</Button>
		{/if}
		<Button href="/" icon={ArrowLeft}>Back to rooms</Button>
	</EmptyState>
</main>
