<script lang="ts">
	import { admin, errorMessage, type AdminUser, type Capabilities, type Role } from '#lib/api';
	import { fieldError } from '#lib/admin/fields.ts';
	import { checkEmail } from '#lib/signup.ts';
	import { Button, Field, Input, Modal, Select, Switch, toast } from '#lib/ui';
	import { session } from '#lib/session.svelte.ts';
	import { checkDisplayName, checkPassword, checkUsername } from '#lib/validate.ts';
	import { site } from '#lib/site.svelte.ts';
	import NewPasswordField from './NewPasswordField.svelte';
	import { CAPABILITIES, NEW_USER_DEFAULTS } from './perms';

	type Props = {
		open?: boolean;
		/** null = create a new user. */
		user: AdminUser | null;
		onsaved?: (user: AdminUser) => void;
	};
	let { open = $bindable(false), user, onsaved }: Props = $props();

	let username = $state('');
	let displayName = $state('');
	let email = $state('');
	let password = $state('');
	let role = $state<Role>('user');
	let caps = $state<Capabilities>({ ...NEW_USER_DEFAULTS });
	let touched = $state(false);
	let busy = $state(false);
	let error = $state<string | null>(null);
	/** The server's word on one field (a taken name or address). */
	let server = $state<{ field: string; message: string } | null>(null);

	const isNew = $derived(!user);
	const isSelf = $derived(!!user && user.id === session.user?.id);

	$effect(() => {
		if (!open) return;
		touched = false;
		error = null;
		server = null;
		email = user?.email ?? '';
		password = '';
		if (user) {
			username = user.username;
			displayName = user.displayName;
			role = user.role;
			caps = {
				canCreateRooms: user.canCreateRooms,
				canUpload: user.canUpload,
				canDownload: user.canDownload,
				canManageLibrary: user.canManageLibrary
			};
		} else {
			username = displayName = '';
			role = 'user';
			caps = { ...NEW_USER_DEFAULTS };
		}
	});

	const errors = $derived({
		username: isNew ? checkUsername(username.trim()) : null,
		// Accounts in production mode have an address; one made before that may stay as it is.
		email:
			site.production && (isNew || email.trim() !== (user?.email ?? '')) ? checkEmail(email) : null,
		displayName: isNew && !displayName.trim() ? null : checkDisplayName(displayName),
		password: isNew ? checkPassword(password, site.passwordMinLength) : null
	});

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		touched = true;
		if (busy || errors.username || errors.email || errors.displayName || errors.password) return;
		busy = true;
		error = null;
		server = null;
		const address = email.trim();
		try {
			let saved: AdminUser;
			if (user) {
				saved = await admin.updateUser(user.id, {
					displayName: displayName.trim(),
					...(isSelf ? {} : { role }),
					...(site.production && address !== (user.email ?? '') ? { email: address } : {}),
					// Production: what a user may do comes from the plan (PRODUCTION §3.2).
					...(site.production ? {} : caps)
				});
				if (isSelf) session.set(saved);
				toast.success('Changes saved');
			} else {
				saved = await admin.createUser({
					username: username.trim(),
					password,
					displayName: displayName.trim() || undefined,
					role,
					...(site.production ? { email: address } : caps)
				});
				toast.success(`Created ${saved.displayName}`);
			}
			onsaved?.(saved);
			open = false;
		} catch (err) {
			const f = fieldError(err);
			if (f.field === 'email' || (f.field === 'username' && isNew)) {
				server = { field: f.field, message: f.message };
			} else error = errorMessage(err);
		} finally {
			busy = false;
		}
	}
</script>

<Modal bind:open title={isNew ? 'New user' : `Edit ${user?.displayName ?? ''}`} size="md">
	<form id="user-form" class="flex flex-col gap-4" onsubmit={submit} novalidate>
		{#if isNew}
			<Field
				label="Username"
				hint="Used to sign in. Letters, numbers, . - _"
				error={(touched ? errors.username : null) ??
					(server?.field === 'username' ? server.message : null)}
			>
				{#snippet children(a)}
					<Input
						{...a}
						bind:value={username}
						autocomplete="off"
						autocapitalize="none"
						spellcheck={false}
						maxlength={32}
					/>
				{/snippet}
			</Field>
		{/if}
		<Field
			label="Display name"
			hint={isNew ? 'Defaults to the username.' : undefined}
			error={touched ? errors.displayName : null}
		>
			{#snippet children(a)}
				<Input
					{...a}
					bind:value={displayName}
					maxlength={40}
					autocomplete="off"
					placeholder={isNew ? username : ''}
				/>
			{/snippet}
		</Field>
		{#if site.production}
			<Field
				label="E-mail"
				error={(touched ? errors.email : null) ??
					(server?.field === 'email' ? server.message : null)}
			>
				{#snippet children(a)}
					<Input
						{...a}
						bind:value={email}
						type="email"
						maxlength={254}
						autocomplete="off"
						spellcheck={false}
					/>
				{/snippet}
			</Field>
		{/if}
		{#if isNew}
			<NewPasswordField bind:value={password} error={touched ? errors.password : null} />
		{/if}
		<Field label="Role" hint={isSelf ? 'You can’t change your own role.' : undefined}>
			{#snippet children(a)}
				<Select
					{...a}
					bind:value={role}
					disabled={isSelf}
					options={[
						{ value: 'user', label: 'User' },
						{ value: 'admin', label: 'Admin' }
					]}
				/>
			{/snippet}
		</Field>
		<fieldset class="flex flex-col border-t border-line pt-3">
			<legend class="mb-1 text-sm font-medium text-muted">Permissions</legend>
			{#if role === 'admin'}
				<p class="py-2 text-sm text-muted">Admins can do everything.</p>
			{:else if site.production}
				<p class="py-2 text-sm text-muted">
					What this account may do comes from its plan. Use “Set plan…” to give one.
				</p>
			{:else}
				{#each CAPABILITIES as c (c.key)}
					<Switch bind:checked={caps[c.key]} label={c.label} description={c.description} />
				{/each}
			{/if}
		</fieldset>
		{#if error}<p class="text-sm text-danger" role="alert">{error}</p>{/if}
	</form>
	{#snippet footer()}
		<Button variant="ghost" onclick={() => (open = false)}>Cancel</Button>
		<Button type="submit" form="user-form" variant="primary" loading={busy}>
			{isNew ? 'Create user' : 'Save changes'}
		</Button>
	{/snippet}
</Modal>
