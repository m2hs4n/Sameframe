<script lang="ts">
	import type { Snippet } from 'svelte';
	import { errorMessage } from '../api/client';
	import Button from './Button.svelte';
	import Input from './Input.svelte';
	import Modal from './Modal.svelte';

	type Props = {
		open?: boolean;
		/** e.g. `Delete “Holiday.mp4”?` — name the thing being destroyed. */
		title: string;
		/** e.g. "This can't be undone." */
		message?: string;
		/** Rich body instead of `message`. */
		body?: Snippet;
		confirmLabel?: string;
		cancelLabel?: string;
		/** Destructive styling (default true). */
		danger?: boolean;
		/** Type-to-confirm: the user must type exactly this text. */
		requireText?: string;
		/** May be async; the dialog shows a spinner, closes on success and shows the error otherwise. */
		onConfirm: () => unknown;
		onCancel?: () => void;
	};

	let {
		open = $bindable(false),
		title,
		message,
		body,
		confirmLabel = 'Delete',
		cancelLabel = 'Cancel',
		danger = true,
		requireText,
		onConfirm,
		onCancel
	}: Props = $props();

	let busy = $state(false);
	let error = $state<string | null>(null);
	let typed = $state('');

	$effect(() => {
		if (open) {
			error = null;
			typed = '';
			busy = false;
		}
	});

	const blocked = $derived(!!requireText && typed.trim() !== requireText);

	async function confirm() {
		if (blocked || busy) return;
		busy = true;
		error = null;
		try {
			await onConfirm();
			open = false;
		} catch (e) {
			error = errorMessage(e);
		} finally {
			busy = false;
		}
	}
</script>

<Modal
	bind:open
	{title}
	size="sm"
	dismissible={!busy}
	onOpenChange={(o) => {
		if (!o) onCancel?.();
	}}
>
	<form
		id="confirm-form"
		class="flex flex-col gap-4"
		onsubmit={(e) => {
			e.preventDefault();
			void confirm();
		}}
	>
		{#if body}
			{@render body()}
		{:else if message}
			<p class="text-base text-muted">{message}</p>
		{/if}
		{#if requireText}
			<label class="flex flex-col gap-1.5">
				<span class="text-sm text-muted">
					Type <span class="font-medium text-text">{requireText}</span> to confirm.
				</span>
				<Input
					bind:value={typed}
					autocomplete="off"
					spellcheck={false}
					aria-label="Confirmation text"
				/>
			</label>
		{/if}
		{#if error}<p class="text-sm text-danger" role="alert">{error}</p>{/if}
	</form>
	{#snippet footer()}
		<Button variant="ghost" onclick={() => (open = false)} disabled={busy}>{cancelLabel}</Button>
		<Button
			type="submit"
			form="confirm-form"
			variant={danger ? 'danger' : 'primary'}
			loading={busy}
			disabled={blocked}
		>
			{confirmLabel}
		</Button>
	{/snippet}
</Modal>
