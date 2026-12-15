<script lang="ts">
	import { errorMessage } from '#lib/api';
	import { Button, Field, Input, Modal } from '#lib/ui';
	import { checkItemName } from '#lib/validate.ts';
	import { baseNameRange } from './library';

	type Props = {
		open?: boolean;
		title: string;
		label?: string;
		/** Starting value (rename). */
		initial?: string;
		/** Select only the part before the extension (file rename). */
		selectBaseName?: boolean;
		confirmLabel: string;
		placeholder?: string;
		/** Throw to show the error inline (e.g. a 409 duplicate name). */
		onsubmit: (name: string) => Promise<unknown>;
	};
	let {
		open = $bindable(false),
		title,
		label = 'Name',
		initial = '',
		selectBaseName = false,
		confirmLabel,
		placeholder,
		onsubmit
	}: Props = $props();

	let name = $state('');
	let busy = $state(false);
	let touched = $state(false);
	let serverError = $state<string | null>(null);
	let inputEl = $state<HTMLInputElement | null>(null);

	$effect(() => {
		if (!open) return;
		name = initial;
		touched = false;
		serverError = null;
		busy = false;
		queueMicrotask(() => {
			if (!inputEl) return;
			if (selectBaseName && initial) inputEl.setSelectionRange(...baseNameRange(initial));
			else inputEl.select();
		});
	});

	const nameError = $derived(checkItemName(name));

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		touched = true;
		if (nameError || busy) return;
		if (initial && name.trim() === initial) {
			open = false;
			return;
		}
		busy = true;
		serverError = null;
		try {
			await onsubmit(name.trim());
			open = false;
		} catch (err) {
			serverError = errorMessage(err);
		} finally {
			busy = false;
		}
	}
</script>

<Modal bind:open {title} size="sm" initialFocus={inputEl} dismissible={!busy}>
	<form id="name-form" onsubmit={submit} novalidate>
		<Field {label} error={serverError ?? (touched || name ? nameError : null)}>
			{#snippet children(a)}
				<Input
					{...a}
					bind:ref={inputEl}
					bind:value={name}
					maxlength={200}
					autocomplete="off"
					spellcheck={false}
					{placeholder}
					oninput={() => (serverError = null)}
				/>
			{/snippet}
		</Field>
	</form>
	{#snippet footer()}
		<Button variant="ghost" onclick={() => (open = false)} disabled={busy}>Cancel</Button>
		<Button type="submit" form="name-form" variant="primary" loading={busy}>{confirmLabel}</Button>
	{/snippet}
</Modal>
