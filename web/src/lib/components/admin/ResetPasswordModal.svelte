<script lang="ts">
	import { admin, errorMessage, type User } from '#lib/api';
	import { Button, Modal, toast } from '#lib/ui';
	import { checkPassword, generatePassword } from '#lib/validate.ts';
	import { serverMeta } from '#lib/meta.svelte.ts';
	import NewPasswordField from './NewPasswordField.svelte';

	type Props = { open?: boolean; user: User | null };
	let { open = $bindable(false), user }: Props = $props();

	let password = $state('');
	let touched = $state(false);
	let busy = $state(false);
	let error = $state<string | null>(null);

	$effect(() => {
		if (open) {
			password = generatePassword(16);
			touched = false;
			error = null;
		}
	});

	const pwError = $derived(checkPassword(password, serverMeta.passwordMinLength));

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		touched = true;
		if (!user || pwError || busy) return;
		busy = true;
		try {
			await admin.updateUser(user.id, { password });
			toast.success(`Password changed for ${user.displayName}`);
			open = false;
		} catch (err) {
			error = errorMessage(err);
		} finally {
			busy = false;
		}
	}
</script>

<Modal
	bind:open
	title="Reset password"
	description="{user?.displayName ?? ''} will be signed out everywhere. Send them the new password."
	size="sm"
>
	<form id="reset-pw" class="flex flex-col gap-3" onsubmit={submit} novalidate>
		<NewPasswordField bind:value={password} label="New password" error={touched ? pwError : null} />
		{#if error}<p class="text-sm text-danger" role="alert">{error}</p>{/if}
	</form>
	{#snippet footer()}
		<Button variant="ghost" onclick={() => (open = false)}>Cancel</Button>
		<Button type="submit" form="reset-pw" variant="primary" loading={busy}>Set password</Button>
	{/snippet}
</Modal>
