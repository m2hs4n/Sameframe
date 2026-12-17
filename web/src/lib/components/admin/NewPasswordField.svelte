<script lang="ts">
	import Copy from '@lucide/svelte/icons/copy';
	import Wand from '@lucide/svelte/icons/wand-sparkles';
	import { copyText } from '#lib/clipboard.ts';
	import { Button, Field, toast } from '#lib/ui';
	import { serverMeta } from '#lib/meta.svelte.ts';
	import { generatePassword, passwordHint } from '#lib/validate.ts';
	import PasswordInput from '../PasswordInput.svelte';

	type Props = { value: string; label?: string; error?: string | null };
	let { value = $bindable(''), label = 'Password', error = null }: Props = $props();
	let visible = $state(false);

	void serverMeta.load();
	const hint = $derived(passwordHint(value, serverMeta.passwordMinLength));

	function generate() {
		value = generatePassword(16);
		visible = true;
	}

	async function copy() {
		if (await copyText(value)) toast.success('Password copied');
		else toast.error('Couldn’t copy. Select the password and copy it yourself.');
	}
</script>

<Field {label} {error} {hint}>
	{#snippet labelAside()}
		<div class="-my-1.5 flex gap-1">
			<Button size="sm" variant="ghost" icon={Wand} onclick={generate}>Generate</Button>
			<Button size="sm" variant="ghost" icon={Copy} onclick={copy} disabled={!value}>Copy</Button>
		</div>
	{/snippet}
	{#snippet children(a)}
		<PasswordInput {...a} bind:value bind:visible autocomplete="new-password" maxlength={200} />
	{/snippet}
</Field>
