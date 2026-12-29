<script lang="ts">
	import { goto } from '$app/navigation';
	import Trash2 from '@lucide/svelte/icons/trash-2';
	import { account as accountApi, errorMessage, isApiError, type User } from '#lib/api';
	import { session } from '#lib/session.svelte.ts';
	import { site } from '#lib/site.svelte.ts';
	import { Button, Card, Field, Modal, toast } from '#lib/ui';
	import PasswordInput from '#lib/components/PasswordInput.svelte';

	/**
	 * "Delete my account" (PRODUCTION §3.1): behind a confirmation that asks for the password. Rooms,
	 * files and sessions go with the account.
	 */
	let { user }: { user: User } = $props();

	let open = $state(false);
	let password = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);
	let passwordEl = $state<HTMLInputElement | null>(null);

	$effect(() => {
		if (open) {
			password = '';
			error = null;
		}
	});

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		if (busy) return;
		if (!password) {
			error = 'Enter your password.';
			return;
		}
		busy = true;
		error = null;
		try {
			await accountApi.deleteAccount(password);
			open = false;
			session.set(null);
			toast.info('Your account was deleted.');
			await goto(site.production ? '/' : '/login', { replace: true });
		} catch (err) {
			error =
				isApiError(err) && err.code === 'wrong_password'
					? err.message || 'That password is wrong.'
					: errorMessage(err);
		} finally {
			busy = false;
		}
	}
</script>

<Card>
	<h2 class="text-md font-semibold">Delete my account</h2>
	<p class="mt-1 text-sm text-muted">
		Your rooms, your files and your plan are deleted with it. This can’t be undone.
	</p>
	<div class="mt-4 flex justify-end">
		<Button variant="danger" icon={Trash2} onclick={() => (open = true)} class="max-sm:w-full">
			Delete my account
		</Button>
	</div>
</Card>

<Modal bind:open title="Delete “{user.username}”?" size="sm" initialFocus={passwordEl}>
	<form id="delete-account" class="flex flex-col gap-4" onsubmit={submit} novalidate>
		<p class="text-base text-muted">
			Your rooms, files, plan and order history go with it. This can’t be undone.
		</p>
		<input
			type="text"
			name="username"
			autocomplete="username"
			value={user.username}
			hidden
			readonly
		/>
		<Field label="Your password" {error}>
			{#snippet children(a)}
				<PasswordInput
					{...a}
					bind:ref={passwordEl}
					bind:value={password}
					autocomplete="current-password"
				/>
			{/snippet}
		</Field>
	</form>
	{#snippet footer()}
		<Button onclick={() => (open = false)}>Keep my account</Button>
		<Button type="submit" form="delete-account" variant="danger" loading={busy}>
			Delete my account
		</Button>
	{/snippet}
</Modal>
