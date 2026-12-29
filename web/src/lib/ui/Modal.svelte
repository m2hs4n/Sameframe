<script lang="ts">
	import { Dialog } from 'bits-ui';
	import { portalTarget } from './layer.svelte';
	import X from '@lucide/svelte/icons/x';
	import type { Snippet } from 'svelte';

	type Props = {
		open?: boolean;
		title: string;
		description?: string;
		/** sm 400 · md 480 · lg 640 · xl 960 px wide on desktop. Always a bottom sheet below `sm`. */
		size?: 'sm' | 'md' | 'lg' | 'xl';
		/** Allow closing with Esc / outside click / the × button. */
		dismissible?: boolean;
		/** Hide the title visually (still announced). */
		hideTitle?: boolean;
		/** Buttons row at the bottom, right-aligned (stacked full width on phones). */
		footer?: Snippet;
		/** Focus this element instead of the first focusable one when opening. */
		initialFocus?: HTMLElement | null;
		onOpenChange?: (open: boolean) => void;
		class?: string;
		children: Snippet;
	};

	let {
		open = $bindable(false),
		title,
		description,
		size = 'md',
		dismissible = true,
		hideTitle = false,
		footer,
		initialFocus = null,
		onOpenChange,
		class: klass = '',
		children
	}: Props = $props();

	const widths = {
		sm: 'sm:w-[min(100%-32px,400px)]',
		md: 'sm:w-[min(100%-32px,480px)]',
		lg: 'sm:w-[min(100%-32px,640px)]',
		xl: 'sm:w-[min(100%-32px,960px)]'
	};
</script>

<Dialog.Root bind:open {onOpenChange}>
	<Dialog.Portal to={portalTarget()}>
		<Dialog.Overlay
			class="fixed inset-0 z-40 bg-scrim data-[state=closed]:animate-fade-out data-[state=open]:animate-fade-in"
		/>
		<Dialog.Content
			interactOutsideBehavior={dismissible ? 'close' : 'ignore'}
			escapeKeydownBehavior={dismissible ? 'close' : 'ignore'}
			onOpenAutoFocus={(e) => {
				if (initialFocus) {
					e.preventDefault();
					initialFocus.focus();
				}
			}}
			class={[
				'fixed z-50 flex flex-col border-line bg-surface text-text shadow-float outline-none',
				// phone: bottom sheet
				'inset-x-0 bottom-0 max-h-[92dvh] rounded-t-sheet border-t',
				'data-[state=closed]:animate-sheet-out data-[state=open]:animate-sheet-in',
				// ≥ sm: centred dialog
				'sm:inset-0 sm:m-auto sm:h-fit sm:max-h-[85dvh] sm:rounded-sheet sm:border',
				'sm:data-[state=closed]:animate-pop-out sm:data-[state=open]:animate-pop-in',
				widths[size],
				klass
			]}
		>
			<div
				class="mx-auto mt-2 h-1 w-10 shrink-0 rounded-full bg-surface-3 sm:hidden"
				aria-hidden="true"
			></div>
			<header class={['flex items-start gap-3 px-5 pt-4 sm:px-6 sm:pt-5', hideTitle && 'sr-only']}>
				<div class="min-w-0 flex-1">
					<Dialog.Title level={2} class="text-lg font-semibold text-balance">{title}</Dialog.Title>
					{#if description}
						<Dialog.Description class="mt-1 text-base text-muted">{description}</Dialog.Description>
					{/if}
				</div>
				{#if dismissible}
					<Dialog.Close
						class="-mt-1 -mr-2 inline-flex size-10 shrink-0 items-center justify-center rounded-control text-muted transition-colors duration-150 hover:bg-surface-2 hover:text-text"
						aria-label="Close"
					>
						<X size={18} strokeWidth={1.75} aria-hidden="true" />
					</Dialog.Close>
				{/if}
			</header>
			<div class="min-h-0 flex-1 overflow-y-auto px-5 py-4 sm:px-6">
				{@render children()}
			</div>
			{#if footer}
				<footer
					class="flex flex-col-reverse gap-2 border-t border-line px-5 py-3 pb-[max(12px,env(safe-area-inset-bottom))] sm:flex-row sm:justify-end sm:px-6 sm:pb-3 [&>*]:w-full sm:[&>*]:w-auto"
				>
					{@render footer()}
				</footer>
			{/if}
		</Dialog.Content>
	</Dialog.Portal>
</Dialog.Root>
