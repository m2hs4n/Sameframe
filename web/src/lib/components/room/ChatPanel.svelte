<script lang="ts">
	/**
	 * Chat tab (DESIGN §6.5): grouped by author within 3 min, system lines centred, linkified
	 * URLs, "Queue this" on media links, auto-scroll only when already at the bottom.
	 */
	import ArrowDown from '@lucide/svelte/icons/arrow-down';
	import ListPlus from '@lucide/svelte/icons/list-plus';
	import MessageSquare from '@lucide/svelte/icons/message-square';
	import { tick } from 'svelte';
	import { Avatar, Badge, EmptyState } from '#lib/ui';
	import { formatAbsolute } from '#lib/format.ts';
	import { groupChat, isMediaUrl, linkify } from '#lib/room/chat.ts';
	import type { RoomStore } from '#lib/room/room.svelte.ts';
	import ChatComposer from './ChatComposer.svelte';

	type Props = {
		store: RoomStore;
		draft: string;
		/** Show the composer at the bottom (hidden on phones, which use the bottom bar). */
		composer?: boolean;
		active: boolean;
		class?: string;
	};
	let {
		store,
		draft = $bindable(''),
		composer = true,
		active,
		class: klass = ''
	}: Props = $props();

	let scroller = $state<HTMLDivElement | null>(null);
	let atBottom = $state(true);
	let unseen = $state(0);

	const groups = $derived(groupChat(store.chat));
	const time = (at: number) =>
		new Intl.DateTimeFormat(undefined, { hour: '2-digit', minute: '2-digit' }).format(at);

	function onScroll() {
		if (!scroller) return;
		atBottom = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 24;
		if (atBottom) unseen = 0;
	}

	function toBottom(smooth = false) {
		scroller?.scrollTo({ top: scroller.scrollHeight, behavior: smooth ? 'smooth' : 'auto' });
		unseen = 0;
	}

	// New messages: follow when at the bottom, otherwise count them for the pill.
	let seen = 0;
	$effect(() => {
		const n = store.chat.length;
		const last = store.chat.at(-1);
		const mine = last?.user?.id === store.self?.userId;
		const added = Math.max(0, n - seen);
		seen = n;
		void tick().then(() => {
			if (atBottom || mine) toBottom();
			else if (added) unseen += added;
		});
	});

	// Switching back to the tab: show the latest.
	$effect(() => {
		if (active) void tick().then(() => atBottom && toBottom());
	});

	function queue(href: string) {
		const idle = !store.playback.media;
		if (store.addUrl(href, idle ? 'now' : 'last')) {
			/* the server confirms with a system line */
		}
	}
</script>

<div class={['flex min-h-0 flex-col', klass]}>
	<div class="relative min-h-0 flex-1">
		<div
			bind:this={scroller}
			onscroll={onScroll}
			class="absolute inset-0 overflow-y-auto overscroll-contain px-3 py-3"
			role="log"
			aria-label="Chat messages"
			aria-live="polite"
			data-testid="chat-log"
		>
			{#if groups.length === 0}
				<EmptyState
					compact
					icon={MessageSquare}
					title="No messages yet."
					description="Say hi to the room."
				/>
			{/if}
			<ul class="flex flex-col gap-3">
				{#each groups as g (g.key)}
					{#if g.kind === 'system'}
						<li
							class="px-4 text-center text-sm text-balance text-faint"
							title={formatAbsolute(g.message.at)}
						>
							{g.message.text}
						</li>
					{:else}
						<li class="group flex gap-2.5">
							<Avatar
								name={g.user.name}
								color={g.user.avatarColor}
								size="md"
								decorative
								class="mt-0.5"
							/>
							<div class="min-w-0 flex-1">
								<p class="flex items-baseline gap-2">
									<span class="truncate text-sm font-semibold">
										{g.user.name}{#if g.user.id === store.self?.userId}<span
												class="ml-1 font-normal text-faint"
											>
												(you)
											</span>{/if}
									</span>
									{#if g.user.guest}<Badge class="self-center">Guest</Badge>{/if}
									<time
										class="shrink-0 text-xs text-faint tabular opacity-0 transition-opacity group-hover:opacity-100 max-md:opacity-100"
										datetime={new Date(g.at).toISOString()}
										title={formatAbsolute(g.at)}
									>
										{time(g.at)}
									</time>
								</p>
								{#each g.messages as m (m.id)}
									<p class="text-base break-words whitespace-pre-wrap" data-testid="chat-message">
										{#each linkify(m.text) as tok, i (i)}
											{#if tok.type === 'text'}{tok.text}{:else}<a
													href={tok.href}
													target="_blank"
													rel="noopener noreferrer"
													class="text-info underline decoration-info/40 underline-offset-2 hover:decoration-info"
												>
													{tok.text}
												</a>{#if isMediaUrl(tok.href) && store.can('queue')}<button
														type="button"
														class="ml-1.5 inline-flex h-6 translate-y-[-1px] items-center gap-1 rounded-full bg-accent-soft px-2 align-middle text-xs font-medium text-accent hover:brightness-110"
														onclick={() => queue(tok.href)}
													>
														<ListPlus size={12} strokeWidth={2} aria-hidden="true" />Queue this
													</button>{/if}{/if}
										{/each}
									</p>
								{/each}
							</div>
						</li>
					{/if}
				{/each}
			</ul>
		</div>
		{#if unseen > 0 && !atBottom}
			<button
				type="button"
				class="absolute bottom-3 left-1/2 inline-flex h-8 -translate-x-1/2 animate-fade-in items-center gap-1.5 rounded-full bg-accent px-3 text-sm font-semibold text-accent-ink shadow-float"
				onclick={() => toBottom(true)}
			>
				New messages
				<ArrowDown size={14} strokeWidth={2} aria-hidden="true" />
			</button>
		{/if}
	</div>
	{#if composer}
		<div class="border-t border-line p-3">
			<ChatComposer {store} bind:value={draft} />
		</div>
	{/if}
</div>
