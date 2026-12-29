<script lang="ts">
	import { goto } from '$app/navigation';
	import { auth, errorMessage } from '#lib/api';
	import { session } from '#lib/session.svelte.ts';
	import { site } from '#lib/site.svelte.ts';
	import { Button, Card, Field, Input } from '#lib/ui';
	import PasswordInput from '#lib/components/PasswordInput.svelte';
	import { checkPassword, checkUsername, passwordHint } from '#lib/validate.ts';
	import { checkEmail, signupErrorPlace } from '#lib/signup.ts';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();

	let username = $state('');
	let email = $state('');
	let password = $state('');
	let touched = $state(false);
	let busy = $state(false);
	let closed = $state(false);
	let formError = $state<string | null>(null);
	let serverErrors = $state<{ username: string | null; email: string | null }>({
		username: null,
		email: null
	});
	let usernameEl = $state<HTMLInputElement | null>(null);

	$effect(() => {
		usernameEl?.focus();
	});

	const errors = $derived({
		username: serverErrors.username ?? checkUsername(username.trim()),
		email: serverErrors.email ?? checkEmail(email),
		password: checkPassword(password, site.passwordMinLength)
	});

	const open = $derived(site.info.signupOpen && !closed);
	const loginHref = $derived(data.demo ? '/login?next=%2Fdemo' : '/login');

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		touched = true;
		formError = null;
		if (errors.username || errors.email || errors.password || busy) return;
		busy = true;
		try {
			const user = await auth.signup({ username: username.trim(), email: email.trim(), password });
			session.set(user);
			await goto(data.next, { replace: true });
		} catch (err) {
			const place = signupErrorPlace(err);
			if (place === 'closed') closed = true;
			else if (place === 'username') serverErrors.username = errorMessage(err);
			else if (place === 'email') serverErrors.email = errorMessage(err);
			else formError = errorMessage(err);
		} finally {
			busy = false;
		}
	}
</script>

<svelte:head><title>{site.title('Create account')}</title></svelte:head>

{#if open}
	<Card class="w-full" padding="none">
		<form class="flex flex-col gap-4 p-5 sm:p-6" onsubmit={submit} novalidate>
			<div>
				<h1 class="text-lg font-semibold">Create your account</h1>
				<p class="mt-1 text-sm text-muted">
					{data.demo
						? 'Then the demo room opens, ready to play.'
						: 'Then choose a plan, or join a friend’s room right away.'}
				</p>
			</div>
			<Field
				label="Username"
				error={touched ? errors.username : null}
				hint="Letters, numbers, dots, dashes and underscores."
			>
				{#snippet children(a)}
					<Input
						{...a}
						bind:ref={usernameEl}
						bind:value={username}
						name="username"
						autocomplete="username"
						autocapitalize="none"
						spellcheck={false}
						maxlength={32}
						oninput={() => (serverErrors.username = null)}
					/>
				{/snippet}
			</Field>
			<Field label="E-mail" error={touched ? errors.email : null}>
				{#snippet children(a)}
					<Input
						{...a}
						bind:value={email}
						type="email"
						name="email"
						autocomplete="email"
						autocapitalize="none"
						spellcheck={false}
						maxlength={254}
						oninput={() => (serverErrors.email = null)}
					/>
				{/snippet}
			</Field>
			<Field
				label="Password"
				hint={passwordHint(password, site.passwordMinLength)}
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
			{#if site.info.hasTerms || site.info.hasPrivacy}
				<p class="text-center text-xs text-muted">
					By creating an account you accept the
					{#if site.info.hasTerms}<a href="/terms" class="text-info hover:underline">terms</a>{/if}
					{#if site.info.hasTerms && site.info.hasPrivacy}and the{/if}
					{#if site.info.hasPrivacy}<a href="/privacy" class="text-info hover:underline">
							privacy policy
						</a>{/if}.
				</p>
			{/if}
		</form>
	</Card>
{:else}
	<Card class="w-full">
		<h1 class="text-lg font-semibold">Sign-up is closed</h1>
		<p class="mt-2 text-base text-muted">
			New accounts can’t be created right now.
			{#if site.info.contact}Ask {site.info.contact} for an invite.{/if}
		</p>
	</Card>
{/if}
<p class="text-center text-sm text-muted">
	Already have an account? <a href={loginHref} class="font-medium text-info hover:underline">
		Sign in
	</a>
</p>
