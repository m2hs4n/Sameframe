<script lang="ts">
	/** Voucher codes (PRODUCTION §7.3, §12.5). */
	import Copy from '@lucide/svelte/icons/copy';
	import Download from '@lucide/svelte/icons/download';
	import Plus from '@lucide/svelte/icons/plus';
	import TicketPercent from '@lucide/svelte/icons/ticket-percent';
	import Trash2 from '@lucide/svelte/icons/trash-2';
	import X from '@lucide/svelte/icons/x';
	import { admin, errorMessage, type Plan, type Voucher } from '#lib/api';
	import { copyText } from '#lib/clipboard.ts';
	import {
		Badge,
		Button,
		ConfirmDialog,
		EmptyState,
		ErrorState,
		Skeleton,
		Time,
		clock,
		toast
	} from '#lib/ui';
	import { plural } from '#lib/format.ts';
	import {
		batchFileName,
		batchText,
		formatCode,
		voucherPeriod,
		voucherStatus,
		type VoucherStatus
	} from '#lib/admin/vouchers.ts';
	import NewCodesModal from './NewCodesModal.svelte';

	const PAGE = 100;

	let vouchers = $state<Voucher[] | null>(null);
	let plans = $state<Plan[]>([]);
	let loadError = $state<string | null>(null);
	let limit = $state(PAGE);
	/** What was just generated: stays until dismissed or the page is left. */
	let batch = $state<Voucher[]>([]);

	async function load() {
		loadError = null;
		try {
			[vouchers, plans] = await Promise.all([admin.listVouchers(), admin.listPlans()]);
		} catch (e) {
			loadError = errorMessage(e);
		}
	}
	$effect(() => {
		void load();
	});

	async function copy(text: string, done: string) {
		if (await copyText(text)) toast.success(done);
		else toast.error('Couldn’t copy. Select the text and copy it yourself.');
	}

	function download() {
		const url = URL.createObjectURL(new Blob([batchText(batch)], { type: 'text/plain' }));
		const a = document.createElement('a');
		a.href = url;
		a.download = batchFileName(batch[0]?.planName ?? '');
		document.body.append(a);
		a.click();
		a.remove();
		setTimeout(() => URL.revokeObjectURL(url), 10_000);
	}

	function created(list: Voucher[]) {
		batch = list;
		vouchers = [...list, ...(vouchers ?? [])];
		toast.success(list.length === 1 ? 'Code generated' : `${list.length} codes generated`);
	}

	let newOpen = $state(false);
	async function openNew() {
		// A plan made in the other tab since this one was loaded.
		try {
			plans = await admin.listPlans();
		} catch {
			/* the ones we have will do */
		}
		newOpen = true;
	}

	let deleteOpen = $state(false);
	let target = $state<Voucher | null>(null);
	async function remove() {
		const code = target?.code;
		if (!code) return;
		await admin.deleteVoucher(code);
		vouchers = (vouchers ?? []).filter((v) => v.code !== code);
		batch = batch.filter((v) => v.code !== code);
		toast.success('Code deleted');
	}
</script>

<div class="flex flex-col gap-4">
	<div class="flex flex-wrap items-center justify-between gap-3">
		<p class="text-base text-muted">
			Codes give a plan without payment here: for gifts, or when you sell somewhere else.
		</p>
		<Button
			variant="primary"
			icon={Plus}
			disabledReason={vouchers && !plans.length ? 'Create a plan first.' : null}
			onclick={openNew}
		>
			Generate codes
		</Button>
	</div>

	{#if batch.length}
		<section
			class="rounded-card border border-accent/40 bg-accent-soft p-4"
			aria-labelledby="batch-title"
			data-testid="code-batch"
		>
			<div class="flex flex-wrap items-center gap-2">
				<h2 id="batch-title" class="min-w-0 flex-1 font-semibold max-sm:basis-full">
					{plural(batch.length, 'new code')} for {batch[0].planName}
				</h2>
				<Button size="sm" icon={Copy} onclick={() => copy(batchText(batch), 'Codes copied')}>
					Copy all
				</Button>
				<Button size="sm" icon={Download} onclick={download}>Download .txt</Button>
				<Button
					size="sm"
					variant="ghost"
					icon={X}
					aria-label="Dismiss the new codes"
					onclick={() => (batch = [])}
				/>
			</div>
			<ul
				class="mt-3 grid max-h-52 gap-x-6 gap-y-1 overflow-y-auto font-mono text-sm sm:grid-cols-2 lg:grid-cols-4"
			>
				{#each batch as v (v.code)}<li class="select-all">{formatCode(v.code)}</li>{/each}
			</ul>
		</section>
	{/if}

	{#if loadError}
		<ErrorState title="Couldn’t load the codes" message={loadError} onRetry={load} />
	{:else if !vouchers}
		<div class="flex flex-col gap-2" aria-busy="true" aria-label="Loading codes">
			{#each [0, 1, 2] as i (i)}
				<div class="flex items-center gap-4 rounded-card border border-line bg-surface p-4">
					<Skeleton class="h-4 w-44" /><Skeleton class="h-4 w-24" />
					<div class="flex-1"></div>
					<Skeleton class="h-8 w-20" rounded="control" />
				</div>
			{/each}
		</div>
	{:else if vouchers.length === 0}
		<EmptyState icon={TicketPercent} title="No codes yet." />
	{:else}
		<ul class="divide-y divide-line overflow-hidden rounded-card border border-line bg-surface">
			{#each vouchers.slice(0, limit) as v (v.code)}
				{@const st = voucherStatus(v, clock.now)}
				<li class="flex flex-col gap-2 p-4 lg:flex-row lg:items-center lg:gap-4">
					<div class="flex min-w-0 items-center gap-2 lg:w-64 lg:shrink-0">
						<code
							class={[
								'font-mono text-sm',
								st === 'active' ? 'text-text' : 'text-faint line-through'
							]}
						>
							{formatCode(v.code)}
						</code>
						{@render badge(st)}
					</div>
					<div class="min-w-0 flex-1">
						<p class="truncate">
							{v.planName}
							<span class="text-sm text-muted">· {voucherPeriod(v.periodDays)}</span>
						</p>
						{#if v.note}<p class="truncate text-sm text-muted" title={v.note}>{v.note}</p>{/if}
					</div>
					<div class="flex items-center gap-4 text-sm text-muted">
						<span class="tabular lg:w-24">
							<span class="text-text">{v.uses} / {v.maxUses}</span> used
						</span>
						<span class="lg:w-36">
							{#if v.expiresAt === null}
								No expiry
							{:else}
								{st === 'expired' ? 'Expired' : 'Expires'} <Time ts={v.expiresAt} />
							{/if}
						</span>
						<div class="ml-auto flex gap-1">
							<Button
								size="sm"
								variant="ghost"
								icon={Copy}
								aria-label="Copy {formatCode(v.code)}"
								tooltip="Copy"
								onclick={() => copy(formatCode(v.code), 'Code copied')}
							/>
							<Button
								size="sm"
								variant="ghost"
								icon={Trash2}
								aria-label="Delete {formatCode(v.code)}"
								tooltip="Delete"
								onclick={() => {
									target = v;
									deleteOpen = true;
								}}
							/>
						</div>
					</div>
				</li>
			{/each}
		</ul>
		{#if vouchers.length > limit}
			<Button class="self-center" onclick={() => (limit += PAGE)}>
				Show more ({vouchers.length - limit})
			</Button>
		{/if}
	{/if}
</div>

{#snippet badge(st: VoucherStatus)}
	{#if st === 'used'}<Badge>Used up</Badge>{:else if st === 'expired'}<Badge>Expired</Badge>{/if}
{/snippet}

<NewCodesModal bind:open={newOpen} {plans} oncreated={created} />
<ConfirmDialog
	bind:open={deleteOpen}
	title="Delete the code {target ? formatCode(target.code) : ''}?"
	message="Nobody can redeem it any more. Plans already started with it keep running."
	confirmLabel="Delete code"
	onConfirm={remove}
/>
