/**
 * The plan editor's form ↔ the API's plan (PRODUCTION §4.1, §12.5). The form holds what is typed:
 * the price in major units, storage in GB. Pure.
 */
import type { Plan, PlanBody } from '../api/types';
import { currencyDigits, majorToMinor, minorToMajor } from '../billing/price';
import { checkWhole, parseWhole } from './fields';

export const MAX_PERKS = 8;
export const MAX_PERK_LENGTH = 80;
export const MAX_STORAGE_MB = 10_000_000;
export const PERIOD_PRESETS = [30, 90, 365] as const;
const MB_PER_GB = 1024;

export type PeriodChoice = '30' | '90' | '365' | 'custom' | 'never';

export type PlanForm = {
	name: string;
	description: string;
	price: string;
	currency: string;
	period: PeriodChoice;
	/** days, with `period: 'custom'` */
	customDays: string;
	noStorage: boolean;
	storageGb: string;
	maxViewers: string;
	maxRooms: string;
	downloads: boolean;
	calls: boolean;
	publicLinks: boolean;
	perks: string[];
	visible: boolean;
	highlight: boolean;
	sort: string;
};

export type PlanFormErrors = Partial<Record<keyof PlanForm, string>>;

/** "4.50" / "4,5" → minor units; null when it is no amount this currency can have. */
export function parsePrice(text: string, currency: string): number | null {
	const t = String(text ?? '')
		.trim()
		.replace(',', '.');
	const m = /^(\d{1,12})(?:\.(\d+))?$/.exec(t);
	if (!m || (m[2]?.replace(/0+$/, '').length ?? 0) > currencyDigits(currency)) return null;
	const minor = majorToMinor(Number(t), currency);
	return Number.isSafeInteger(minor) ? minor : null;
}

/** 450 USD → "4.50"; 500 USD → "5"; 500 JPY → "500" */
export function priceText(minor: number, currency: string): string {
	const major = minorToMajor(minor, currency);
	return Number.isInteger(major) ? String(major) : major.toFixed(currencyDigits(currency));
}

/** "1.5" GB → 1536 MB; null when it is not a positive number. */
export function gbToMb(text: string): number | null {
	const t = String(text ?? '')
		.trim()
		.replace(',', '.');
	if (!/^\d+(\.\d+)?$/.test(t)) return null;
	const mb = Math.round(Number(t) * MB_PER_GB);
	return mb > 0 ? mb : null;
}

/** 1536 → "1.5" (exact: 1/1024 has a finite decimal form). */
export const mbToGb = (mb: number): string => String(mb / MB_PER_GB);

export function periodChoice(days: number): Pick<PlanForm, 'period' | 'customDays'> {
	if (days === 0) return { period: 'never', customDays: '' };
	if ((PERIOD_PRESETS as readonly number[]).includes(days)) {
		return { period: String(days) as PeriodChoice, customDays: '' };
	}
	return { period: 'custom', customDays: String(days) };
}

export function periodDays(f: Pick<PlanForm, 'period' | 'customDays'>): number | null {
	if (f.period === 'never') return 0;
	return f.period === 'custom' ? parseWhole(f.customDays) : Number(f.period);
}

export function newPlanForm(existing: Pick<Plan, 'currency' | 'sort'>[] = []): PlanForm {
	return {
		name: '',
		description: '',
		price: '',
		currency: existing[0]?.currency ?? 'USD',
		period: '30',
		customDays: '',
		noStorage: false,
		storageGb: '2',
		maxViewers: '5',
		maxRooms: '1',
		downloads: false,
		calls: true,
		publicLinks: true,
		perks: [],
		visible: true,
		highlight: false,
		sort: String(existing.length ? Math.max(...existing.map((p) => p.sort)) + 1 : 1)
	};
}

export function planToForm(p: Plan): PlanForm {
	return {
		name: p.name,
		description: p.description,
		price: priceText(p.priceMinor, p.currency),
		currency: p.currency,
		...periodChoice(p.periodDays),
		noStorage: p.storageMb === 0,
		storageGb: p.storageMb ? mbToGb(p.storageMb) : '',
		maxViewers: String(p.maxViewers),
		maxRooms: String(p.maxRooms),
		downloads: p.downloads,
		calls: p.calls,
		publicLinks: p.publicLinks,
		perks: [...p.perks],
		visible: p.visible,
		highlight: p.highlight,
		sort: String(p.sort)
	};
}

const isCurrency = (c: string) => /^[A-Za-z]{3}$/.test(c.trim());
const parseSort = (t: string) => (/^-?\d{1,7}$/.test(String(t).trim()) ? Number(t) : null);

export function planFormErrors(f: PlanForm): PlanFormErrors {
	const e: PlanFormErrors = {};
	const name = f.name.trim();
	if (!name) e.name = 'Enter a name.';
	else if (name.length > 40) e.name = 'At most 40 characters.';
	if (f.description.trim().length > 200) e.description = 'At most 200 characters.';
	if (!isCurrency(f.currency)) e.currency = 'Three letters, such as USD.';
	else if (parsePrice(f.price, f.currency) === null) {
		const d = currencyDigits(f.currency);
		e.price = !f.price.trim()
			? 'Enter a price. 0 makes the plan free.'
			: d === 0
				? `Enter a whole amount: ${f.currency.toUpperCase()} has no decimals.`
				: `Enter an amount with at most ${d} decimals.`;
	}
	if (f.period === 'custom') {
		const bad = checkWhole(f.customDays, 1, 3650);
		if (bad) e.customDays = bad;
	}
	if (!f.noStorage) {
		const mb = gbToMb(f.storageGb);
		if (mb === null) e.storageGb = 'Enter a size, or choose “No storage”.';
		else if (mb > MAX_STORAGE_MB) e.storageGb = 'At most 9,765 GB.';
	}
	const viewers = checkWhole(f.maxViewers, 1, 500);
	if (viewers) e.maxViewers = viewers;
	const rooms = checkWhole(f.maxRooms, 1, 100);
	if (rooms) e.maxRooms = rooms;
	if (f.perks.some((p) => p.trim().length > MAX_PERK_LENGTH)) {
		e.perks = `Each line can have at most ${MAX_PERK_LENGTH} characters.`;
	} else if (f.perks.filter((p) => p.trim()).length > MAX_PERKS) {
		e.perks = `At most ${MAX_PERKS} lines.`;
	}
	const sort = parseSort(f.sort);
	if (sort === null || Math.abs(sort) > 1_000_000) e.sort = 'Enter a whole number.';
	return e;
}

/** The API body; call it only when `planFormErrors` is empty (bad fields become 0 / 1). */
export function formToPlan(f: PlanForm): PlanBody {
	const currency = isCurrency(f.currency) ? f.currency.trim().toUpperCase() : 'USD';
	const storageMb = f.noStorage ? 0 : (gbToMb(f.storageGb) ?? 0);
	return {
		name: f.name.trim(),
		description: f.description.trim(),
		perks: f.perks.map((p) => p.trim()).filter(Boolean),
		priceMinor: parsePrice(f.price, currency) ?? 0,
		currency,
		periodDays: periodDays(f) ?? 0,
		storageMb,
		maxViewers: parseWhole(f.maxViewers) ?? 1,
		maxRooms: parseWhole(f.maxRooms) ?? 1,
		// Downloads land in the library: they need storage (PRODUCTION §3.2).
		downloads: f.downloads && storageMb > 0,
		calls: f.calls,
		publicLinks: f.publicLinks,
		visible: f.visible,
		highlight: f.highlight,
		sort: parseSort(f.sort) ?? 0
	};
}

/** The plan the pricing card previews while typing. */
export function previewPlan(f: PlanForm): Plan {
	const body = formToPlan(f);
	return { id: 'preview', createdAt: 0, ...body, name: body.name || 'Plan name' };
}

/** The form field a server error is about. */
export function planErrorField(field: string | null): keyof PlanForm | null {
	const map: Record<string, keyof PlanForm> = {
		priceMinor: 'price',
		periodDays: 'customDays',
		storageMb: 'storageGb'
	};
	const same: (keyof PlanForm)[] = [
		'name',
		'description',
		'perks',
		'currency',
		'maxViewers',
		'maxRooms',
		'sort'
	];
	if (!field) return null;
	return map[field] ?? same.find((k) => k === field) ?? null;
}

/** "Downloads · Calls · Public links", or "–". */
export function extrasText(p: Pick<Plan, 'downloads' | 'calls' | 'publicLinks'>): string {
	return (
		[p.downloads && 'Downloads', p.calls && 'Calls', p.publicLinks && 'Public links']
			.filter(Boolean)
			.join(' · ') || '–'
	);
}
