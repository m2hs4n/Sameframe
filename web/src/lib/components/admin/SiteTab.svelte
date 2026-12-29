<script lang="ts">
	/**
	 * Site settings (PRODUCTION §8, §12.5), saved per group. Private mode shows the name and the
	 * switch for public room links only.
	 */
	import FolderOpen from '@lucide/svelte/icons/folder-open';
	import type { Snippet } from 'svelte';
	import { tick } from 'svelte';
	import { admin, errorMessage, library, type DemoMedia, type SiteSettings } from '#lib/api';
	import {
		Button,
		Card,
		ErrorState,
		Field,
		Input,
		Segmented,
		Select,
		Skeleton,
		Switch,
		Textarea,
		toast
	} from '#lib/ui';
	import type { SiteGroup } from '#lib/admin/checklist.ts';
	import { fieldError } from '#lib/admin/fields.ts';
	import { focusInvalid } from '#lib/admin/focus.ts';
	import { groupErrors, groupPatch, siteGroups } from '#lib/admin/site-form.ts';
	import { site } from '#lib/site.svelte.ts';
	import LibraryPicker from '#lib/components/room/LibraryPicker.svelte';

	/** `focus`: scroll to this group once loaded (from the setup checklist). */
	let { focus = null }: { focus?: SiteGroup | null } = $props();

	let saved = $state.raw<SiteSettings | null>(null);
	let draft = $state<SiteSettings | null>(null);
	let loadError = $state<string | null>(null);
	let errors = $state<Record<string, string>>({});
	let groupError = $state<{ group: SiteGroup; message: string } | null>(null);
	let saving = $state<SiteGroup | null>(null);

	const mode = $derived(site.info.mode);
	const groups = $derived(siteGroups(mode));

	async function load() {
		loadError = null;
		try {
			const s = await admin.getSiteSettings();
			saved = s;
			draft = structuredClone(s);
			source = s.demo.media?.kind ?? 'url';
			void nameDemoFile(s.demo.media);
		} catch (e) {
			loadError = errorMessage(e);
		}
	}
	$effect(() => {
		void load();
	});
	$effect(() => {
		if (!focus || !draft) return;
		const id = `site-${focus}`;
		void tick().then(() => document.getElementById(id)?.scrollIntoView({ block: 'start' }));
	});

	function dirty(group: SiteGroup): boolean {
		return !!draft && !!saved && groupPatch(group, mode, draft, saved) !== null;
	}

	async function save(group: SiteGroup) {
		if (!draft || !saved || saving) return;
		groupError = null;
		errors = groupErrors(group, draft);
		if (Object.keys(errors).length) return void focusInvalid(`site-${group}`);
		const patch = groupPatch(group, mode, $state.snapshot(draft), saved);
		if (!patch) return;
		saving = group;
		try {
			const next = await admin.updateSiteSettings(patch);
			saved = next;
			// The server trims and normalises; other groups keep what is being typed there.
			for (const k of Object.keys(patch) as (keyof SiteSettings)[]) {
				Object.assign(draft, { [k]: structuredClone(next[k]) });
			}
			toast.success('Saved');
			await site.reload();
		} catch (e) {
			const f = fieldError(e);
			if (f.field && (f.field in patch || f.field.startsWith('demo.'))) {
				errors = { [f.field]: f.message };
				void focusInvalid(`site-${group}`);
			} else groupError = { group, message: f.message };
		} finally {
			saving = null;
		}
	}

	/* ---- demo ---- */

	let source = $state<'url' | 'file'>('url');
	let pickerOpen = $state(false);
	let fileName = $state<string | null>(null);

	async function nameDemoFile(m: DemoMedia | null) {
		if (m?.kind !== 'file') return;
		try {
			fileName = (await library.getFile(m.fileId)).name;
		} catch {
			fileName = 'This file is no longer in the library';
		}
	}

	function setSource(kind: 'url' | 'file') {
		source = kind;
		if (!draft || !saved || draft.demo.media?.kind === kind) return;
		// Back to what is stored when that is of this kind, else empty.
		draft.demo.media = saved.demo.media?.kind === kind ? { ...saved.demo.media } : null;
		void nameDemoFile(draft.demo.media);
	}
	const demoUrl = $derived(draft?.demo.media?.kind === 'url' ? draft.demo.media.url : '');
	const demoError = $derived(
		errors['demo.media'] ?? errors['demo.media.url'] ?? errors['demo.media.fileId'] ?? null
	);

	const SEATS = Array.from({ length: 10 }, (_, i) => ({
		value: String(i + 1),
		label: i === 0 ? '1 person' : `${i + 1} people`
	}));

	const TITLES: Record<SiteGroup, { title: string; text: string }> = $derived({
		identity: {
			title: 'Identity',
			text: site.production
				? 'The name and tagline of your site, and how people reach you.'
				: 'The name in the header and in page titles.'
		},
		landing: {
			title: 'Landing page',
			text: 'The first words visitors read. Empty fields use the built-in text.'
		},
		signup: { title: 'Sign-up', text: 'Who can create an account.' },
		payments: { title: 'Payments', text: 'For plans that are not paid by card.' },
		demo: {
			title: 'Demo',
			text: 'One film every account can watch without a plan. Changing it closes open demo rooms.'
		},
		legal: {
			title: 'Legal',
			text: 'Plain text. Each page exists once it has text; line breaks are kept.'
		},
		github: { title: 'GitHub section', text: 'The open-source band on the landing page.' },
		guests: {
			title: 'Public room links',
			text: 'Room owners can share a link that lets people in without an account.'
		}
	});
</script>

{#snippet group(id: SiteGroup, body: Snippet)}
	<Card id="site-{id}" class="scroll-mt-20" role="group" aria-labelledby="site-{id}-title">
		<form
			novalidate
			onsubmit={(e) => {
				e.preventDefault();
				void save(id);
			}}
		>
			<div class="grid gap-5 lg:grid-cols-[220px_minmax(0,1fr)] lg:gap-8">
				<div>
					<h2 id="site-{id}-title" class="text-md font-semibold">{TITLES[id].title}</h2>
					<p class="mt-1 text-sm text-muted">{TITLES[id].text}</p>
				</div>
				<div class="flex min-w-0 flex-col gap-4">
					{@render body()}
					{#if groupError?.group === id}
						<p class="text-sm text-danger" role="alert">{groupError.message}</p>
					{/if}
					<div class="flex justify-end">
						<Button
							type="submit"
							variant={dirty(id) ? 'primary' : 'secondary'}
							disabled={!dirty(id)}
							loading={saving === id}
							aria-label="Save {TITLES[id].title}"
						>
							Save
						</Button>
					</div>
				</div>
			</div>
		</form>
	</Card>
{/snippet}

{#if loadError}
	<ErrorState title="Couldn’t load the site settings" message={loadError} onRetry={load} />
{:else if !draft}
	<div class="flex flex-col gap-4" aria-busy="true" aria-label="Loading site settings">
		{#each [0, 1, 2] as i (i)}
			<Card>
				<Skeleton class="h-5 w-28" /><Skeleton class="mt-4 h-10 w-full" rounded="control" />
			</Card>
		{/each}
	</div>
{:else}
	<div class="flex flex-col gap-4">
		{#each groups as g (g)}
			{#if g === 'identity'}{@render group(g, identity)}
			{:else if g === 'landing'}{@render group(g, landing)}
			{:else if g === 'signup'}{@render group(g, signup)}
			{:else if g === 'payments'}{@render group(g, payments)}
			{:else if g === 'demo'}{@render group(g, demo)}
			{:else if g === 'legal'}{@render group(g, legal)}
			{:else if g === 'github'}{@render group(g, github)}
			{:else}{@render group(g, guests)}{/if}
		{/each}
	</div>
{/if}

{#snippet identity()}
	{#if draft}
		<Field label="Site name" error={errors.siteName}>
			{#snippet children(a)}
				<Input {...a} bind:value={draft!.siteName} maxlength={40} autocomplete="off" />
			{/snippet}
		</Field>
		{#if site.production}
			<Field label="Tagline" error={errors.tagline}>
				{#snippet children(a)}
					<Input {...a} bind:value={draft!.tagline} maxlength={120} autocomplete="off" />
				{/snippet}
			</Field>
			<Field
				label="Contact"
				hint="An address, a link or a sentence. Shown in the footer and next to unpaid orders."
				error={errors.contact}
			>
				{#snippet children(a)}
					<Input {...a} bind:value={draft!.contact} maxlength={200} autocomplete="off" />
				{/snippet}
			</Field>
		{/if}
	{/if}
{/snippet}

{#snippet landing()}
	<Field label="Headline" error={errors.heroTitle}>
		{#snippet children(a)}
			<Input
				{...a}
				bind:value={draft!.heroTitle}
				maxlength={80}
				autocomplete="off"
				placeholder="Watch together. Same frame, every screen."
			/>
		{/snippet}
	</Field>
	<Field label="Introduction" error={errors.heroText}>
		{#snippet children(a)}
			<Textarea {...a} bind:value={draft!.heroText} maxlength={300} rows={3} />
		{/snippet}
	</Field>
{/snippet}

{#snippet signup()}
	<Switch
		bind:checked={draft!.signupOpen}
		label="Anyone can sign up"
		description="Off: only you and your invite links create accounts."
	/>
{/snippet}

{#snippet payments()}
	<Switch
		bind:checked={draft!.manualPayments}
		label="Manual payments"
		description="People order, pay you directly, and you mark the order paid."
	/>
	<Field
		label="Payment instructions"
		hint="Shown with every unpaid order: bank details, an address, what to write in the note."
		error={errors.paymentInstructions}
	>
		{#snippet children(a)}
			<Textarea
				{...a}
				bind:value={draft!.paymentInstructions}
				maxlength={2000}
				rows={5}
				disabled={!draft!.manualPayments}
			/>
		{/snippet}
	</Field>
	<p class="text-sm text-muted">
		{site.info.payments.stripe
			? 'Card payments with Stripe are on.'
			: 'Card payments with Stripe are off. They are set up in the server’s configuration.'}
	</p>
{/snippet}

{#snippet demo()}
	<Switch bind:checked={draft!.demo.enabled} label="Offer the demo" />
	<div class="flex flex-col gap-2">
		<Segmented
			label="Where the demo film comes from"
			value={source}
			options={[
				{ value: 'url', label: 'A link' },
				{ value: 'file', label: 'My library' }
			]}
			onchange={setSource}
			class="self-start"
		/>
		{#if source === 'url'}
			<Field
				label="Link"
				hint="YouTube, an HLS playlist (.m3u8) or a link to a media file."
				error={demoError}
			>
				{#snippet children(a)}
					<Input
						{...a}
						type="url"
						inputmode="url"
						autocomplete="off"
						spellcheck={false}
						value={demoUrl}
						oninput={(e) => {
							const url = e.currentTarget.value.trim();
							draft!.demo.media = url ? { kind: 'url', url } : null;
						}}
					/>
				{/snippet}
			</Field>
		{:else}
			<div class="flex flex-wrap items-center gap-3">
				<Button icon={FolderOpen} onclick={() => (pickerOpen = true)}>
					Choose from my library
				</Button>
				<span class="min-w-0 flex-1 truncate text-base text-muted">
					{draft!.demo.media?.kind === 'file' ? (fileName ?? '…') : 'Nothing chosen yet'}
				</span>
			</div>
			{#if demoError}<p class="text-sm text-danger" role="alert">{demoError}</p>{/if}
		{/if}
	</div>
	<Field
		label="People in one demo room"
		hint="Two lets somebody try it with a friend."
		error={errors['demo.seats']}
		class="max-w-60"
	>
		{#snippet children(a)}
			<Select
				{...a}
				bind:value={() => String(draft!.demo.seats), (v) => (draft!.demo.seats = Number(v))}
				options={SEATS}
			/>
		{/snippet}
	</Field>
{/snippet}

{#snippet legal()}
	<Field label="Terms" error={errors.terms}>
		{#snippet children(a)}
			<Textarea {...a} bind:value={draft!.terms} maxlength={50000} rows={8} />
		{/snippet}
	</Field>
	<Field label="Privacy" error={errors.privacy}>
		{#snippet children(a)}
			<Textarea {...a} bind:value={draft!.privacy} maxlength={50000} rows={8} />
		{/snippet}
	</Field>
{/snippet}

{#snippet github()}
	<Switch
		bind:checked={draft!.showGithub}
		label="Show the open-source section"
		description="A short band with a link to the project on GitHub."
	/>
{/snippet}

{#snippet guests()}
	<Switch
		bind:checked={draft!.guestLinks}
		label="Allow public room links"
		description="Off: existing links stop working until you allow them again."
	/>
{/snippet}

<LibraryPicker
	bind:open={pickerOpen}
	busyRoom={false}
	choose="Use as the demo"
	onPick={(f) => {
		if (!draft) return;
		draft.demo.media = { kind: 'file', fileId: f.id };
		fileName = f.name;
	}}
/>
