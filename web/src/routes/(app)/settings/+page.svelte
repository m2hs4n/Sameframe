<script lang="ts">
	import LogOut from '@lucide/svelte/icons/log-out';
	import Monitor from '@lucide/svelte/icons/monitor';
	import Moon from '@lucide/svelte/icons/moon';
	import Sun from '@lucide/svelte/icons/sun';
	import { auth, errorMessage, isApiError } from '#lib/api';
	import { session, userCan, type Capability } from '#lib/session.svelte.ts';
	import { theme, type ThemePref } from '#lib/theme.svelte.ts';
	import { Avatar, Badge, Button, Card, Field, Input, Segmented, toast } from '#lib/ui';
	import { checkDisplayName, checkPassword, passwordHint } from '#lib/validate.ts';
	import { site } from '#lib/site.svelte.ts';
	import PageHeader from '#lib/components/PageHeader.svelte';
	import PasswordInput from '#lib/components/PasswordInput.svelte';
	import ColorSwatches from '#lib/components/settings/ColorSwatches.svelte';
	import EmailCard from '#lib/components/settings/EmailCard.svelte';
	import DeleteAccountCard from '#lib/components/settings/DeleteAccountCard.svelte';

	// Signing out empties the session a moment before this page is left: keep showing the last user.
	let user = $state.raw(session.user!);
	$effect.pre(() => {
		if (session.user) user = session.user;
	});

	// ---- Profile ----
	let displayName = $state(session.user?.displayName ?? '');
	let avatarColor = $state(session.user?.avatarColor ?? '#ffb224');
	let savingProfile = $state(false);
	const nameError = $derived(checkDisplayName(displayName));
	const dirty = $derived(
		displayName.trim() !== user.displayName ||
			avatarColor.toLowerCase() !== user.avatarColor.toLowerCase()
	);

	async function saveProfile(e: SubmitEvent) {
		e.preventDefault();
		if (nameError || !dirty || savingProfile) return;
		savingProfile = true;
		try {
			session.set(await auth.updateMe({ displayName: displayName.trim(), avatarColor }));
			toast.success('Profile saved');
		} catch (err) {
			toast.error(errorMessage(err));
		} finally {
			savingProfile = false;
		}
	}

	// ---- Password ----
	let current = $state('');
	let next = $state('');
	let confirm = $state('');
	let pwTouched = $state(false);
	let pwBusy = $state(false);
	let pwError = $state<string | null>(null);
	/** Server verdict on the current password (cleared when it is edited). */
	let currentError = $state<string | null>(null);
	const pwErrors = $derived({
		current: current ? null : 'Enter your current password.',
		next: checkPassword(next, site.passwordMinLength),
		confirm: confirm === next ? null : 'The passwords don’t match.'
	});

	async function changePassword(e: SubmitEvent) {
		e.preventDefault();
		pwTouched = true;
		pwError = null;
		currentError = null;
		if (pwErrors.current || pwErrors.next || pwErrors.confirm || pwBusy) return;
		pwBusy = true;
		try {
			await auth.changePassword({ current, new: next });
			current = next = confirm = '';
			pwTouched = false;
			toast.success('Password changed. Other devices were signed out.');
		} catch (err) {
			// A wrong current password is a 400 with code `wrong_password`: show it on that
			// field, in the server's words.
			if (isApiError(err) && err.code === 'wrong_password') {
				currentError = err.message || 'Your current password is wrong.';
				pwError = null;
			} else {
				pwError = errorMessage(err);
			}
		} finally {
			pwBusy = false;
		}
	}

	const CAPS: { cap: Capability; label: string }[] = [
		{ cap: 'createRooms', label: 'Create rooms' },
		{ cap: 'upload', label: 'Upload' },
		{ cap: 'download', label: 'Download from links' },
		{ cap: 'manageLibrary', label: 'Manage library' }
	];
	const THEMES: { value: ThemePref; label: string; icon: typeof Moon }[] = [
		{ value: 'dark', label: 'Dark', icon: Moon },
		{ value: 'light', label: 'Light', icon: Sun },
		{ value: 'system', label: 'System', icon: Monitor }
	];
</script>

<svelte:head><title>{site.title('Profile')}</title></svelte:head>

<div class="mx-auto flex max-w-2xl flex-col gap-6">
	<PageHeader title="Profile" />

	<Card>
		<form class="flex flex-col gap-5" onsubmit={saveProfile} novalidate>
			<div class="flex items-center gap-4">
				<Avatar
					name={displayName.trim() || user.username}
					color={avatarColor}
					size="xl"
					decorative
				/>
				<div class="min-w-0">
					<p class="truncate text-lg font-semibold">{displayName.trim() || user.username}</p>
					<p class="truncate text-sm text-muted">
						@{user.username}
						{#if user.role === 'admin'}<Badge tone="accent" class="ml-1 align-middle">
								Admin
							</Badge>{/if}
					</p>
				</div>
			</div>
			<Field
				label="Display name"
				hint="Shown to others in rooms and chat."
				error={displayName ? nameError : 'Enter a name.'}
			>
				{#snippet children(a)}
					<Input {...a} bind:value={displayName} maxlength={40} autocomplete="nickname" />
				{/snippet}
			</Field>
			<div class="flex flex-col gap-2">
				<span class="text-sm font-medium" id="color-label">Avatar colour</span>
				<ColorSwatches bind:value={avatarColor} />
			</div>
			<div class="flex justify-end">
				<Button
					type="submit"
					variant="primary"
					loading={savingProfile}
					disabled={!dirty || !!nameError}
					class="max-sm:w-full"
				>
					Save profile
				</Button>
			</div>
		</form>
	</Card>

	<EmailCard {user} />

	<Card>
		<h2 class="text-md font-semibold">Appearance</h2>
		<div class="mt-3 flex flex-wrap items-center justify-between gap-3">
			<span class="text-base text-muted" id="theme-label">Theme</span>
			<Segmented
				label="Theme"
				value={theme.pref}
				options={THEMES}
				onchange={(v) => theme.set(v)}
				class="max-sm:w-full"
				block={false}
			/>
		</div>
	</Card>

	<Card>
		<h2 class="text-md font-semibold">Change password</h2>
		<p class="mt-1 text-sm text-muted">You’ll stay signed in here; other devices are signed out.</p>
		<form class="mt-4 flex flex-col gap-4" onsubmit={changePassword} novalidate>
			<input
				type="text"
				name="username"
				autocomplete="username"
				value={user.username}
				hidden
				readonly
			/>
			<Field label="Current password" error={currentError ?? (pwTouched ? pwErrors.current : null)}>
				{#snippet children(a)}
					<PasswordInput
						{...a}
						bind:value={current}
						autocomplete="current-password"
						oninput={() => (currentError = null)}
					/>
				{/snippet}
			</Field>
			<Field
				label="New password"
				hint={passwordHint(next, site.passwordMinLength)}
				error={pwTouched ? pwErrors.next : null}
			>
				{#snippet children(a)}
					<PasswordInput {...a} bind:value={next} autocomplete="new-password" maxlength={200} />
				{/snippet}
			</Field>
			<Field label="Confirm new password" error={pwTouched ? pwErrors.confirm : null}>
				{#snippet children(a)}
					<PasswordInput {...a} bind:value={confirm} autocomplete="new-password" maxlength={200} />
				{/snippet}
			</Field>
			{#if pwError}<p class="text-sm text-danger" role="alert">{pwError}</p>{/if}
			<div class="flex justify-end">
				<Button type="submit" loading={pwBusy} class="max-sm:w-full">Change password</Button>
			</div>
		</form>
	</Card>

	<Card>
		<h2 class="text-md font-semibold">Account</h2>
		<p class="mt-1 text-sm text-muted">
			{user.role === 'admin'
				? 'You’re an administrator and can do everything.'
				: 'What your account can do:'}
		</p>
		{#if user.role !== 'admin'}
			<ul class="mt-3 flex flex-wrap gap-2">
				{#each CAPS as c (c.cap)}
					{@const ok = userCan(user, c.cap)}
					<li>
						<Badge tone={ok ? 'ok' : 'neutral'} size="md" class={ok ? '' : 'line-through'}>
							{c.label}
						</Badge>
					</li>
				{/each}
			</ul>
		{/if}
		<div class="mt-4 flex justify-end border-t border-line pt-4">
			<Button
				variant="danger"
				icon={LogOut}
				onclick={() => session.signOut()}
				class="max-sm:w-full"
			>
				Sign out
			</Button>
		</div>
	</Card>
	{#if site.production}
		<DeleteAccountCard {user} />
	{/if}
</div>
