<script lang="ts">
	import Ticket from '@lucide/svelte/icons/ticket';
	import { account as accountApi, errorMessage, type Account, type Order } from '#lib/api';
	import { Button, Field, Input, toast } from '#lib/ui';

	/** "Have a code?" (PRODUCTION §7.3): one field; dashes and case don't matter. */
	type Props = { onredeemed: (order: Order, account: Account) => void };
	let { onredeemed }: Props = $props();

	let code = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		error = null;
		const c = code.trim();
		if (!c) {
			error = 'Enter the code.';
			return;
		}
		if (busy) return;
		busy = true;
		try {
			const res = await accountApi.redeem(c);
			code = '';
			toast.success(`Code redeemed: ${res.order.planName}`);
			onredeemed(res.order, res.account);
		} catch (err) {
			error = errorMessage(err);
		} finally {
			busy = false;
		}
	}
</script>

<form class="flex flex-col gap-3 sm:flex-row sm:items-start" onsubmit={submit} novalidate>
	<Field label="Code" hideLabel {error} class="flex-1">
		{#snippet children(a)}
			<Input
				{...a}
				bind:value={code}
				placeholder="XXXX-XXXX-XXXX-XXXX"
				autocomplete="off"
				autocapitalize="characters"
				spellcheck={false}
				maxlength={40}
				class="font-mono"
			/>
		{/snippet}
	</Field>
	<Button type="submit" icon={Ticket} loading={busy}>Redeem</Button>
</form>
