<script lang="ts">
	import Check from '@lucide/svelte/icons/check';
	import Copy from '@lucide/svelte/icons/copy';
	import { copyText } from '../clipboard';
	import Button from './Button.svelte';
	import Input from './Input.svelte';
	import { toast } from './toast.svelte';

	type Props = {
		value: string;
		/** Accessible name of the field. */
		label: string;
		/** Toast text after copying. */
		copiedMessage?: string;
		mono?: boolean;
		id?: string;
		class?: string;
	};

	let {
		value,
		label,
		copiedMessage = 'Copied',
		mono = false,
		id,
		class: klass = ''
	}: Props = $props();
	let copied = $state(false);
	let timer: ReturnType<typeof setTimeout> | undefined;

	async function copy() {
		if (await copyText(value)) {
			copied = true;
			toast.success(copiedMessage);
			clearTimeout(timer);
			timer = setTimeout(() => (copied = false), 1500);
		} else {
			toast.error('Couldn’t copy. Select the text and copy it yourself.');
		}
	}
</script>

<div class={['flex gap-2', klass]}>
	<Input
		{id}
		{value}
		readonly
		aria-label={label}
		class={mono ? 'font-mono [&_input]:font-mono [&_input]:text-sm' : ''}
		onfocus={(e) => (e.currentTarget as HTMLInputElement).select()}
	/>
	<Button icon={copied ? Check : Copy} onclick={copy} aria-label="Copy {label.toLowerCase()}">
		Copy
	</Button>
</div>
