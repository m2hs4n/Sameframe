<script lang="ts">
	/**
	 * Landscape / full screen / theatre (DESIGN §8.2): the people in the call float as small
	 * bubbles along the right edge of the picture, with your microphone and camera at hand. They
	 * can be hidden (remembered).
	 */
	import Users from '@lucide/svelte/icons/users';
	import X from '@lucide/svelte/icons/x';
	import { buildPeople } from '#lib/call/people.ts';
	import type { RoomStore } from '#lib/room/room.svelte.ts';
	import CallToggle from './CallToggle.svelte';
	import PersonTile from './PersonTile.svelte';

	type Props = { store: RoomStore; controlsVisible: boolean };
	let { store, controlsVisible }: Props = $props();

	const call = $derived(store.call);
	const callers = $derived(
		buildPeople({
			members: store.members,
			peers: call.peers,
			selfUserId: store.self?.userId ?? null,
			selfPeerId: call.selfPeerId,
			selfActive: call.active,
			selfAudio: call.audio,
			selfVideo: call.video,
			preview: call.preview,
			links: call.links,
			speaking: call.speaking
		}).filter((p) => p.inCall)
	);

	const KEY = 'sameframe.bubbles.hidden';
	let hidden = $state(read());
	function read() {
		try {
			return localStorage.getItem(KEY) === '1';
		} catch {
			return false;
		}
	}
	function toggle() {
		hidden = !hidden;
		try {
			localStorage.setItem(KEY, hidden ? '1' : '0');
		} catch {
			/* storage unavailable */
		}
	}
</script>

{#if callers.length}
	<div
		class={[
			'pointer-events-none absolute top-2 right-2 z-20 flex flex-col items-end gap-2 transition-[bottom] duration-150',
			controlsVisible ? 'bottom-24' : 'bottom-2'
		]}
		data-testid="call-bubbles"
	>
		<button
			type="button"
			class="pointer-events-auto inline-flex size-9 shrink-0 items-center justify-center rounded-full bg-black/55 text-white hover:bg-black/70"
			aria-label={hidden ? 'Show people in the call' : 'Hide people in the call'}
			aria-pressed={!hidden}
			onclick={toggle}
		>
			{#if hidden}
				<Users size={16} strokeWidth={1.75} aria-hidden="true" />
			{:else}
				<X size={16} strokeWidth={1.75} aria-hidden="true" />
			{/if}
		</button>
		{#if !hidden}
			<ul
				class="flex min-h-0 [scrollbar-width:none] flex-col items-center gap-2 overflow-y-auto p-0.5"
				aria-label="In the call"
			>
				{#each callers as p (p.user.id)}
					<li><PersonTile {store} person={p} variant="bubble" /></li>
				{/each}
			</ul>
			{#if call.inCall}
				<div class="pointer-events-auto flex shrink-0 flex-col gap-1.5">
					<CallToggle
						kind="mic"
						onMedia
						round
						on={call.wanted.mic}
						busy={call.pending.mic}
						onclick={() => call.toggleMic()}
					/>
					<CallToggle
						kind="camera"
						onMedia
						round
						on={call.wanted.camera}
						busy={call.pending.camera}
						onclick={() => call.toggleCamera()}
					/>
				</div>
			{/if}
		{/if}
	</div>
{/if}
