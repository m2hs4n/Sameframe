/** Voucher codes in the admin's Codes tab (PRODUCTION §7.3, §12.5). Pure. */
import type { CreateVouchersBody, Voucher } from '../api/types';
import { formatDuration } from '../billing/price';
import { checkWhole, parseWhole } from './fields';
import { periodDays, type PeriodChoice } from './plan-form';

/** `XXXX-XXXX-XXXX-XXXX`, whatever dashes and case came in. */
export function formatCode(code: string): string {
	const plain = code.replace(/[^A-Za-z0-9]/g, '').toUpperCase();
	return plain.match(/.{1,4}/g)?.join('-') ?? '';
}

/** One code per line, for the clipboard and the text file. */
export function batchText(vouchers: Pick<Voucher, 'code'>[]): string {
	return vouchers.map((v) => formatCode(v.code)).join('\n') + (vouchers.length ? '\n' : '');
}

/** `codes-movie-night-2027-01-31.txt` */
export function batchFileName(planName: string, now = new Date()): string {
	const slug = planName
		.toLowerCase()
		.replace(/[^a-z0-9]+/g, '-')
		.replace(/^-+|-+$/g, '');
	const pad = (n: number) => String(n).padStart(2, '0');
	const date = `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
	return `codes-${slug ? `${slug}-` : ''}${date}.txt`;
}

export type VoucherStatus = 'active' | 'used' | 'expired';
export function voucherStatus(
	v: Pick<Voucher, 'uses' | 'maxUses' | 'expiresAt'>,
	now: number
): VoucherStatus {
	if (v.uses >= v.maxUses) return 'used';
	if (v.expiresAt !== null && v.expiresAt <= now) return 'expired';
	return 'active';
}

/** "The plan’s period", "30 days", "never ends" */
export function voucherPeriod(days: number | null): string {
	if (days === null) return 'the plan’s period';
	return days === 0 ? 'never ends' : formatDuration(days);
}

export type VoucherForm = {
	planId: string;
	count: string;
	maxUses: string;
	period: PeriodChoice | 'plan';
	customDays: string;
	/** "" = the codes don't expire */
	expiresInDays: string;
	note: string;
};
export type VoucherFormErrors = Partial<Record<keyof VoucherForm, string>>;

export const newVoucherForm = (planId = ''): VoucherForm => ({
	planId,
	count: '1',
	maxUses: '1',
	period: 'plan',
	customDays: '',
	expiresInDays: '',
	note: ''
});

export function voucherFormErrors(f: VoucherForm): VoucherFormErrors {
	const e: VoucherFormErrors = {};
	const put = (k: keyof VoucherForm, bad: string | null) => {
		if (bad) e[k] = bad;
	};
	if (!f.planId) e.planId = 'Choose a plan.';
	put('count', checkWhole(f.count, 1, 500));
	put('maxUses', checkWhole(f.maxUses, 1, 100_000));
	if (f.period === 'custom') put('customDays', checkWhole(f.customDays, 1, 3650));
	if (String(f.expiresInDays ?? '').trim()) {
		put('expiresInDays', checkWhole(f.expiresInDays, 1, 3650));
	}
	if (f.note.trim().length > 500) e.note = 'At most 500 characters.';
	return e;
}

export function voucherBody(f: VoucherForm): CreateVouchersBody {
	const days =
		f.period === 'plan' ? null : periodDays({ period: f.period, customDays: f.customDays });
	const expires = parseWhole(f.expiresInDays);
	const note = f.note.trim();
	return {
		planId: f.planId,
		count: parseWhole(f.count) ?? 1,
		maxUses: parseWhole(f.maxUses) ?? 1,
		...(days !== null ? { periodDays: days } : {}),
		...(expires !== null ? { expiresInDays: expires } : {}),
		...(note ? { note } : {})
	};
}
