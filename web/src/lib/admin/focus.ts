import { tick } from 'svelte';

/** After a refused save: puts the cursor in the first field with an error, which scrolls to it. */
export async function focusInvalid(formId: string): Promise<void> {
	await tick();
	document
		.getElementById(formId)
		?.querySelector<HTMLElement>('input[aria-invalid=true], textarea[aria-invalid=true]')
		?.focus();
}
