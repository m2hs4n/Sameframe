<script lang="ts">
	import { goto } from '$app/navigation';
	import LogIn from '@lucide/svelte/icons/log-in';
	import Link from '@lucide/svelte/icons/link';
	import { Button, Input } from '#lib/ui';
	import { parseRoomInput } from '#lib/validate.ts';

	let { class: klass = '' }: { class?: string } = $props();

	let value = $state('');
	let error = $state<string | null>(null);

	function submit(e: SubmitEvent) {
		e.preventDefault();
		const id = parseRoomInput(value);
		if (!id) {
			error = 'That doesn’t look like a room link or code.';
			return;
		}
		error = null;
		void goto(`/room/${encodeURIComponent(id)}`);
	}
</script>

<form class={['flex flex-col gap-1', klass]} onsubmit={submit} novalidate>
	<div class="flex gap-2">
		<Input
			bind:value
			icon={Link}
			placeholder="Join by link or code"
			aria-label="Room link or code"
			aria-describedby={error ? 'join-error' : undefined}
			invalid={!!error}
			autocomplete="off"
			autocapitalize="none"
			spellcheck={false}
			oninput={() => (error = null)}
		/>
		<Button type="submit" icon={LogIn} disabled={!value.trim()}>Join</Button>
	</div>
	{#if error}<p id="join-error" class="text-sm text-danger" role="alert">{error}</p>{/if}
</form>
