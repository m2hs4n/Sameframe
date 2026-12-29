/**
 * Money, periods and storage for plans and orders (PRODUCTION §4.1, §12.1).
 *
 * Amounts travel in the currency's smallest unit (`priceMinor`). How many fraction digits a
 * currency has comes from `Intl` (CLDR) — the same source the admin's plan editor uses to turn
 * typed major units into minor ones, so what is typed is what is shown.
 */
import { formatBytes } from '../format';
import type { Plan } from '../api/types';

/** 1 MB of `storageMb` = 2^20 bytes (like the server's other `*_MB` settings). */
export const MB = 1024 * 1024;

const digitsCache = new Map<string, number>();

/** Fraction digits of an ISO 4217 currency per `Intl` (USD 2, JPY 0, KWD 3); unknown → 2. */
export function currencyDigits(currency: string): number {
	const code = currency.toUpperCase();
	let d = digitsCache.get(code);
	if (d === undefined) {
		try {
			d = new Intl.NumberFormat('en', { style: 'currency', currency: code }).resolvedOptions()
				.maximumFractionDigits;
		} catch {
			d = 2;
		}
		digitsCache.set(code, d ?? 2);
	}
	return d ?? 2;
}

/** 1250 USD → 12.5; 500 JPY → 500; 1500 KWD → 1.5 */
export function minorToMajor(minor: number, currency: string): number {
	return minor / 10 ** currencyDigits(currency);
}

/** 12.5 USD → 1250 (rounded to the currency's smallest unit). */
export function majorToMinor(major: number, currency: string): number {
	return Math.round(major * 10 ** currencyDigits(currency));
}

/**
 * `$5`, `$4.50`, `€9`, `¥500`, `KWD 1.250` — whole amounts without decimals, otherwise all of
 * the currency's digits. An unknown currency code falls back to `12.50 XYZ`.
 */
export function formatMoney(minor: number, currency: string, locale?: string): string {
	const code = currency.toUpperCase();
	const digits = currencyDigits(code);
	const major = minor / 10 ** digits;
	const whole = Number.isInteger(major);
	try {
		return new Intl.NumberFormat(locale, {
			style: 'currency',
			currency: code,
			minimumFractionDigits: whole ? 0 : digits,
			maximumFractionDigits: digits
		}).format(major);
	} catch {
		return `${major.toFixed(whole ? 0 : digits)} ${code}`;
	}
}

/**
 * The period after a price: `/ 30 days`, `/ day`, `/ year` (365), `/ 2 years` (730), `once`
 * (0 = never expires).
 */
export function formatPeriod(days: number): string {
	if (!days) return 'once';
	if (days === 1) return '/ day';
	if (days % 365 === 0) {
		const years = days / 365;
		return years === 1 ? '/ year' : `/ ${years} years`;
	}
	return `/ ${days} days`;
}

/** How long a period lasts, as words: `30 days`, `1 day`, `1 year`, `2 years`, `no end`. */
export function formatDuration(days: number): string {
	if (!days) return 'no end';
	if (days % 365 === 0) {
		const years = days / 365;
		return years === 1 ? '1 year' : `${years} years`;
	}
	return days === 1 ? '1 day' : `${days} days`;
}

export type PriceParts = {
	/** `$5`, `Free` */
	amount: string;
	/** `/ 30 days`, `once`, `for 30 days` (free with an end), `` (free, no end) */
	period: string;
	free: boolean;
};

/** A plan's price as the pricing card shows it. */
export function planPrice(
	plan: Pick<Plan, 'priceMinor' | 'currency' | 'periodDays'>,
	locale?: string
): PriceParts {
	if (plan.priceMinor <= 0) {
		return {
			amount: 'Free',
			period: plan.periodDays ? `for ${formatDuration(plan.periodDays)}` : '',
			free: true
		};
	}
	return {
		amount: formatMoney(plan.priceMinor, plan.currency, locale),
		period: formatPeriod(plan.periodDays),
		free: false
	};
}

/** One line: `$5 / 30 days`, `$50 once`, `Free`, `Free for 30 days`. */
export function formatPlanPrice(
	plan: Pick<Plan, 'priceMinor' | 'currency' | 'periodDays'>,
	locale?: string
): string {
	const p = planPrice(plan, locale);
	return p.period ? `${p.amount} ${p.period}` : p.amount;
}

/** `2 GB`, `500 MB`, `1.5 TB`; 0 → `No storage`. */
export function formatStorageMb(mb: number): string {
	return mb > 0 ? formatBytes(mb * MB) : 'No storage';
}

/** `1.2 GB of 2 GB` */
export function formatUsage(usedBytes: number, totalBytes: number): string {
	return `${formatBytes(Math.max(0, usedBytes))} of ${formatBytes(totalBytes)}`;
}

/** `12 Mar 2027` — the date a plan ends. */
export function formatDate(ts: number, locale?: string): string {
	return new Intl.DateTimeFormat(locale, {
		day: 'numeric',
		month: 'short',
		year: 'numeric'
	}).format(ts);
}

/** `18 days left`, `1 day left`, `less than a day left`. */
export function timeLeft(expiresAt: number, now = Date.now()): string {
	const days = Math.floor((expiresAt - now) / 86_400_000);
	if (days < 1) return 'less than a day left';
	return days === 1 ? '1 day left' : `${days} days left`;
}
