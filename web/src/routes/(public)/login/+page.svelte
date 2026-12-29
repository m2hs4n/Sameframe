<script lang="ts">
	import { site } from '#lib/site.svelte.ts';
	import { goto } from '$app/navigation';
	import { auth, errorMessage, isApiError } from '#lib/api';
	import { session } from '#lib/session.svelte.ts';
	import { Button, Card, Field, Input } from '#lib/ui';
	import PasswordInput from '#lib/components/PasswordInput.svelte';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
	const signupHref = $derived(data.next === '/demo' ? '/signup?demo=1' : '/signup');

	let username = $state('');
	let password = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);
	let usernameEl = $state<HTMLInputElement | null>(null);

	$effect(() => {
		usernameEl?.focus();
	});

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		if (busy) return;
		error = null;
		if (!username.trim() || !password) {
			error = site.production
				? 'Enter your username or e-mail and your password.'
				: 'Enter your username and password.';
			return;
		}
		busy = true;
		try {
			const user = await auth.login({ username: username.trim(), password });
			session.set(user);
			await goto(data.next, { replace: true });
		} catch (err) {
			error =
				isApiError(err) && err.status === 401
					? site.production
						? 'That account and password don’t match.'
						: 'That username and password don’t match.'
					: errorMessage(err);
			password = '';
		} finally {
			busy = false;
		}
	}
</script>

<svelte:head><title>{site.title('Sign in')}</title></svelte:head>

<Card class="w-full" padding="none">
	<form class="flex flex-col gap-4 p-5 sm:p-6" onsubmit={submit} novalidate>
		<h1 class="text-lg font-semibold">Sign in</h1>
		<Field label={site.production ? 'Username or e-mail' : 'Username'}>
			{#snippet children(a)}
				<Input
					{...a}
					bind:ref={usernameEl}
					bind:value={username}
					name="username"
					autocomplete="username"
					autocapitalize="none"
					spellcheck={false}
				/>
			{/snippet}
		</Field>
		<Field label="Password">
			{#snippet children(a)}
				<PasswordInput {...a} bind:value={password} autocomplete="current-password" />
			{/snippet}
		</Field>
		{#if error}
			<p class="rounded-control bg-danger/10 px-3 py-2 text-sm text-danger" role="alert">{error}</p>
		{/if}
		<Button type="submit" variant="primary" block loading={busy}>Sign in</Button>
	</form>
</Card>
{#if site.production && site.info.signupOpen}
	<p class="text-center text-sm text-muted">
		New here? <a href={signupHref} class="font-medium text-info hover:underline">Create account</a>
	</p>
{:else}
	<p class="text-center text-sm text-muted">Accounts are created by an administrator.</p>
{/if}
