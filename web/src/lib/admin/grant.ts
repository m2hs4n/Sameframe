/** "Set plan…" on a user, and how a user's plan reads in the table (PRODUCTION §7.5, §12.5). Pure. */
import type { SetSubscriptionBody, Subscription } from '../api/types';
import { isSubscriptionActive } from '../billing/plans';
import { formatDate, timeLeft } from '../billing/price';

export type GrantForm = {
	/** "" = no plan */
	planId: string;
	end: 'period' | 'date' | 'never';
	/** `<input type="date">` value */
	date: string;
};

/** The end of that day in the operator's time zone, as epoch ms. */
export function endOfDay(date: string): number | null {
	const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date);
	if (!m) return null;
	const [y, mo, d] = [Number(m[1]), Number(m[2]), Number(m[3])];
	const t = new Date(y, mo - 1, d, 23, 59, 59, 999);
	return t.getMonth() === mo - 1 && t.getDate() === d ? t.getTime() : null;
}

export function toDateInput(ts: number): string {
	const d = new Date(ts);
	const pad = (n: number) => String(n).padStart(2, '0');
	return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

export function grantError(f: GrantForm, now = Date.now()): string | null {
	if (!f.planId || f.end !== 'date') return null;
	const t = endOfDay(f.date);
	if (t === null) return 'Pick a date.';
	return t <= now ? 'Pick today or a later date.' : null;
}

export function grantBody(f: GrantForm): SetSubscriptionBody {
	if (!f.planId) return { planId: null };
	if (f.end === 'never') return { planId: f.planId, expiresAt: null };
	if (f.end === 'date') return { planId: f.planId, expiresAt: endOfDay(f.date) };
	return { planId: f.planId };
}

/** The plan column: name and "18 days left" / "never ends" / "ended 3 Mar 2027". */
export function planCell(
	s: Subscription | null | undefined,
	now = Date.now()
): { name: string; detail: string; active: boolean } | null {
	if (!s) return null;
	const active = isSubscriptionActive(s, now);
	const detail =
		s.expiresAt === null
			? active
				? 'never ends'
				: 'ended'
			: active
				? `ends in ${timeLeft(s.expiresAt, now).replace(/ left$/, '')}`
				: `ended ${formatDate(s.expiresAt)}`;
	return { name: s.planName, detail, active };
}
