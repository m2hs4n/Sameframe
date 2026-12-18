<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import Link2Off from '@lucide/svelte/icons/link-2-off';
	import { auth, errorMessage, isApiError } from '#lib/api';
	import { session } from '#lib/session.svelte.ts';
	import { Button, Card, ErrorState, Field, Input, Skeleton } from '#lib/ui';
	import PasswordInput from '#lib/components/PasswordInput.svelte';
	import { checkDisplayName, checkPassword, checkUsername, passwordHint } from '#lib/validate.ts';
	import { serverMeta } from '#lib/meta.svelte.ts';

	const code = $derived(page.params.code ?? '');

	let status = $state<'loading' | 'valid' | 'invalid' | 'error'>('loading');
	let loadError = $state('');

	async function check() {
		status = 'loading';
		try {
			status = (await auth.checkInvite(code)) ? 'valid' : 'invalid';
		} catch (e) {
			if (isApiError(e) && e.status === 404) status = 'invalid';
			else {
				loadError = errorMessage(e);
				status = 'error';
			}
		}
	}

	$effect(() => {
		void check();
	});

	let username = $state('');
	let displayName = $state('');
	let password = $state('');
	let touched = $state(false);
	let busy = $state(false);
	let formError = $state<string | null>(null);

	const errors = $derived({
		username: checkUsername(username.trim()),
		displayName: displayName.trim() ? checkDisplayName(displayName) : null,
		password: checkPassword(password, serverMeta.passwordMinLength)
	});
	void serverMeta.load();

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		touched = true;
		formError = null;
		if (errors.username || errors.displayName || errors.password || busy) return;
		busy = true;
		try {
			const user = await auth.register({
				code,
				username: username.trim(),
				password,
				displayName: displayName.trim() || undefined
			});
			session.set(user);
			await goto('/', { replace: true });
		} catch (err) {
			if (isApiError(err) && (err.status === 404 || err.status === 410)) status = 'invalid';
			else formError = errorMessage(err);
		} finally {
			busy = false;
		}
	}
</script>

<svelte:head><title>Accept invite · Sameframe</title></svelte:head>

{#if status === 'loading'}
	<Card class="flex w-full flex-col gap-4">
		<Skeleton class="h-6 w-3/4" />
		<Skeleton class="h-4 w-1/2" />
		<Skeleton class="mt-2 h-10 w-full" rounded="control" />
		<Skeleton class="h-10 w-full" rounded="control" />
		<Skeleton class="h-10 w-full" rounded="control" />
	</Card>
{:else if status === 'error'}
	<ErrorState
		class="w-full"
		title="Couldn’t check this invite"
		message={loadError}
		onRetry={check}
	/>
{:else if status === 'invalid'}
	<Card class="flex w-full flex-col items-center gap-3 text-center">
		<div class="flex size-12 items-center justify-center rounded-full bg-surface-2 text-muted">
			<Link2Off size={22} strokeWidth={1.75} aria-hidden="true" />
		</div>
		<h1 class="text-lg font-semibold">This invite link doesn’t work</h1>
		<p class="text-base text-muted">
			It may have expired or already been used. Ask the person who sent it for a new one.
		</p>
		<Button href="/login" class="mt-2" block>Go to sign in</Button>
	</Card>
{:else}
	<Card class="w-full" padding="none">
		<form class="flex flex-col gap-4 p-5 sm:p-6" onsubmit={submit} novalidate>
			<div>
				<h1 class="text-lg font-semibold">You’ve been invited to Sameframe</h1>
				<p class="mt-1 text-base text-muted">Choose how you’ll sign in.</p>
			</div>
			<Field
				label="Username"
				hint="3–32 letters, numbers, dots, dashes or underscores."
				error={touched ? errors.username : null}
			>
				{#snippet children(a)}
					<Input
						{...a}
						bind:value={username}
						autocomplete="username"
						autocapitalize="none"
						spellcheck={false}
						maxlength={32}
					/>
				{/snippet}
			</Field>
			<Field
				label="Display name"
				hint="What others see. Defaults to your username."
				error={touched ? errors.displayName : null}
			>
				{#snippet children(a)}
					<Input
						{...a}
						bind:value={displayName}
						autocomplete="nickname"
						maxlength={40}
						placeholder={username}
					/>
				{/snippet}
			</Field>
			<Field
				label="Password"
				hint={passwordHint(password, serverMeta.passwordMinLength)}
				error={touched ? errors.password : null}
			>
				{#snippet children(a)}
					<PasswordInput {...a} bind:value={password} autocomplete="new-password" maxlength={200} />
				{/snippet}
			</Field>
			{#if formError}
				<p class="rounded-control bg-danger/10 px-3 py-2 text-sm text-danger" role="alert">
					{formError}
				</p>
			{/if}
			<Button type="submit" variant="primary" block loading={busy}>Create account</Button>
		</form>
	</Card>
	<p class="text-center text-sm text-muted">
		Already have an account? <a href="/login" class="text-info underline-offset-2 hover:underline">
			Sign in
		</a>
	</p>
{/if}
