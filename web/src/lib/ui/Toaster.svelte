<script lang="ts">
	import CircleCheck from '@lucide/svelte/icons/circle-check';
	import CircleAlert from '@lucide/svelte/icons/circle-alert';
	import Info from '@lucide/svelte/icons/info';
	import TriangleAlert from '@lucide/svelte/icons/triangle-alert';
	import X from '@lucide/svelte/icons/x';
	import { toast, type ToastTone } from './toast.svelte';

	const icons = { success: CircleCheck, error: CircleAlert, info: Info, warn: TriangleAlert };
	const tones: Record<ToastTone, string> = {
		neutral: 'text-muted',
		success: 'text-ok',
		error: 'text-danger',
		info: 'text-info',
		warn: 'text-warn'
	};
</script>

<!-- Mounted once in the root layout. Bottom-centre on phones, bottom-right from `sm`. -->
<section
	aria-label="Notifications"
	class="pointer-events-none fixed inset-x-0 z-[60] flex flex-col items-center gap-2 px-3 sm:right-4 sm:left-auto sm:items-end sm:px-0"
	style="bottom: calc(var(--toast-offset, 16px) + env(safe-area-inset-bottom))"
>
	<ol class="flex w-full flex-col items-center gap-2 sm:w-auto sm:items-end">
		{#each toast.items as t (t.id)}
			{@const Icon = t.tone === 'neutral' ? null : icons[t.tone]}
			<li
				role={t.tone === 'error' ? 'alert' : 'status'}
				aria-live={t.tone === 'error' ? 'assertive' : 'polite'}
				class="pointer-events-auto flex w-full max-w-sm animate-pop-in items-center gap-3 rounded-card border border-line bg-surface-2 py-2 pr-2 pl-3.5 text-base text-text shadow-float sm:w-96"
				onpointerenter={() => toast.hold(t.id)}
				onpointerleave={() => toast.release(t.id)}
				onfocusin={() => toast.hold(t.id)}
				onfocusout={() => toast.release(t.id)}
			>
				{#if Icon}<Icon
						size={18}
						strokeWidth={1.75}
						class={['shrink-0', tones[t.tone]]}
						aria-hidden="true"
					/>{/if}
				<p class="min-w-0 flex-1 py-1.5 break-words">{t.message}</p>
				{#if t.action}
					{@const action = t.action}
					<button
						type="button"
						class="h-9 shrink-0 rounded-control px-3 text-sm font-semibold text-accent hover:bg-accent-soft"
						onclick={() => {
							action.onClick();
							toast.dismiss(t.id);
						}}
					>
						{action.label}
					</button>
				{/if}
				<button
					type="button"
					aria-label="Dismiss"
					class="inline-flex size-9 shrink-0 items-center justify-center rounded-control text-faint hover:bg-surface-3 hover:text-text"
					onclick={() => toast.dismiss(t.id)}
				>
					<X size={16} strokeWidth={1.75} aria-hidden="true" />
				</button>
			</li>
		{/each}
	</ol>
</section>
