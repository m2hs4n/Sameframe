<script lang="ts">
	import { auth, errorMessage, isApiError, type User } from '#lib/api';
	import { session } from '#lib/session.svelte.ts';
	import { checkEmail } from '#lib/signup.ts';
	import { Button, Card, Field, Input, toast } from '#lib/ui';
	import PasswordInput from '#lib/components/PasswordInput.svelte';

	/**
	 * The account's e-mail address (PRODUCTION §10.1, §12.3). A new address needs the current
	 * password; a taken one is a 409.
	 */
	let { user }: { user: User } = $props();

	let email = $state(session.user?.email ?? '');
	let password = $state('');
	let touched = $state(false);
	let busy = $state(false);
	let emailServerError = $state<string | null>(null);
	let passwordError = $state<string | null>(null);
	let formError = $state<string | null>(null);

	const changed = $derived(email.trim().toLowerCase() !== (user.email ?? '').toLowerCase());
	const emailError = $derived(emailServerError ?? (changed ? checkEmail(email) : null));

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		touched = true;
		formError = null;
		passwordError = null;
		if (!changed || emailError || busy) return;
		if (!password) {
			passwordError = 'Enter your current password to change the address.';
			return;
		}
		busy = true;
		try {
			session.set(await auth.updateMe({ email: email.trim(), password }));
			password = '';
			touched = false;
			toast.success('E-mail address changed');
		} catch (err) {
			if (isApiError(err) && err.code === 'wrong_password') {
				passwordError = err.message || 'Your current password is wrong.';
			} else if (isApiError(err) && (err.status === 409 || err.status === 400)) {
				emailServerError = errorMessage(err);
			} else {
				formError = errorMessage(err);
			}
		} finally {
			busy = false;
		}
	}
</script>

<Card>
	<h2 class="text-md font-semibold">E-mail</h2>
	<p class="mt-1 text-sm text-muted">
		{user.email
			? 'Used to sign in. Only you and the administrators can see it.'
			: 'No address yet. Only you and the administrators can see it.'}
	</p>
	<form class="mt-4 flex flex-col gap-4" onsubmit={submit} novalidate>
		<input
			type="text"
			name="username"
			autocomplete="username"
			value={user.username}
			hidden
			readonly
		/>
		<Field label="E-mail address" error={touched || emailServerError ? emailError : null}>
			{#snippet children(a)}
				<Input
					{...a}
					bind:value={email}
					type="email"
					autocomplete="email"
					autocapitalize="none"
					spellcheck={false}
					maxlength={254}
					oninput={() => (emailServerError = null)}
				/>
			{/snippet}
		</Field>
		{#if changed}
			<Field label="Current password" error={passwordError}>
				{#snippet children(a)}
					<PasswordInput
						{...a}
						bind:value={password}
						autocomplete="current-password"
						oninput={() => (passwordError = null)}
					/>
				{/snippet}
			</Field>
		{/if}
		{#if formError}<p class="text-sm text-danger" role="alert">{formError}</p>{/if}
		<div class="flex justify-end">
			<Button type="submit" loading={busy} disabled={!changed} class="max-sm:w-full">
				Change e-mail
			</Button>
		</div>
	</form>
</Card>
