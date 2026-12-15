<script lang="ts">
	import { admin, errorMessage, type Capabilities, type Invite } from '#lib/api';
	import { Button, CopyField, Field, Modal, Segmented, Select, Switch } from '#lib/ui';
	import { formatDayTime } from '#lib/format.ts';
	import { CAPABILITIES, PRESETS, matchPreset } from './perms';

	type Props = { open?: boolean; oncreated?: (invite: Invite) => void };
	let { open = $bindable(false), oncreated }: Props = $props();

	const USES = ['1', '2', '5', '10', '25', '100'] as const;
	const EXPIRY = [
		{ value: '1', label: '1 hour' },
		{ value: '24', label: '1 day' },
		{ value: '168', label: '7 days' },
		{ value: '720', label: '30 days' }
	];

	let maxUses = $state('1');
	let expires = $state('168');
	let caps = $state<Capabilities>({ ...PRESETS[1].caps });
	let busy = $state(false);
	let error = $state<string | null>(null);
	let created = $state<Invite | null>(null);

	$effect(() => {
		if (open) {
			maxUses = '1';
			expires = '168';
			caps = { ...PRESETS[1].caps };
			error = null;
			created = null;
		}
	});

	const preset = $derived(matchPreset(caps));

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		if (busy) return;
		busy = true;
		error = null;
		try {
			created = await admin.createInvite({
				maxUses: Number(maxUses),
				expiresInHours: Number(expires),
				...caps
			});
			oncreated?.(created);
		} catch (err) {
			error = errorMessage(err);
		} finally {
			busy = false;
		}
	}
</script>

<Modal bind:open title={created ? 'Invite created' : 'New invite'} size="md">
	{#if created}
		<div class="flex flex-col gap-3">
			<Field label="Invite link">
				{#snippet children(a)}
					<CopyField
						id={a.id}
						value={admin.inviteLink(created!.code)}
						label="Invite link"
						copiedMessage="Invite link copied"
						mono
					/>
				{/snippet}
			</Field>
			<p class="text-sm text-muted">
				Works for {created.maxUses === 1 ? 'one person' : `${created.maxUses} people`} until
				{formatDayTime(created.expiresAt)}.
			</p>
		</div>
	{:else}
		<form id="invite-form" class="flex flex-col gap-4" onsubmit={submit}>
			<div class="grid grid-cols-2 gap-3">
				<Field label="Uses">
					{#snippet children(a)}
						<Select
							{...a}
							bind:value={maxUses}
							options={USES.map((u) => ({
								value: u,
								label: u === '1' ? '1 person' : `${u} people`
							}))}
						/>
					{/snippet}
				</Field>
				<Field label="Expires after">
					{#snippet children(a)}
						<Select {...a} bind:value={expires} options={EXPIRY} />
					{/snippet}
				</Field>
			</div>
			<fieldset class="flex flex-col gap-2 border-t border-line pt-4">
				<legend class="mb-1 text-sm font-medium text-muted">New accounts can</legend>
				<Segmented
					label="Permission preset"
					block
					size="sm"
					value={preset}
					options={[
						...PRESETS.map((p) => ({ value: p.value, label: p.label })),
						{ value: 'custom', label: 'Custom' }
					]}
					onchange={(v) => {
						const p = PRESETS.find((x) => x.value === v);
						if (p) caps = { ...p.caps };
					}}
				/>
				<div class="flex flex-col">
					{#each CAPABILITIES as c (c.key)}
						<Switch bind:checked={caps[c.key]} label={c.label} description={c.description} />
					{/each}
				</div>
			</fieldset>
			{#if error}<p class="text-sm text-danger" role="alert">{error}</p>{/if}
		</form>
	{/if}
	{#snippet footer()}
		{#if created}
			<Button variant="primary" onclick={() => (open = false)}>Done</Button>
		{:else}
			<Button variant="ghost" onclick={() => (open = false)}>Cancel</Button>
			<Button type="submit" form="invite-form" variant="primary" loading={busy}>
				Create invite
			</Button>
		{/if}
	{/snippet}
</Modal>
