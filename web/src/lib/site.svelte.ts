/**
 * What the server is (HOSTED §8): mode, site name, texts, plans, payments, demo — from the public
 * `GET /api/site`, loaded once before the first page renders (root `+layout.ts`).
 *
 * If `/api/site` fails (a server older than the hosted edition, or a hiccup) the app runs with
 * private-mode defaults, and the password minimum still comes from `GET /api/meta` when that
 * answers. The server validates everything again, so a stale value is never a hole.
 */
import { getSite } from './api/site';
import { meta as fetchMeta } from './api/auth';
import type { Meta, Plan, SiteInfo } from './api/types';

export const DEFAULT_SITE_NAME = 'Sameframe';
export const GITHUB_URL = 'https://github.com/m2hs4n/Sameframe';

export const DEFAULT_SITE: Readonly<SiteInfo> = {
	mode: 'private',
	version: '',
	passwordMinLength: 1,
	siteName: DEFAULT_SITE_NAME,
	tagline: 'Watch together, in sync.',
	heroTitle: '',
	heroText: '',
	showGithub: true,
	githubUrl: GITHUB_URL,
	contact: '',
	signupOpen: false,
	demo: false,
	hasTerms: false,
	hasPrivacy: false,
	payments: { manual: false, stripe: false },
	plans: []
};

const str = (v: unknown, fallback: string) => (typeof v === 'string' ? v : fallback);
const bool = (v: unknown, fallback: boolean) => (typeof v === 'boolean' ? v : fallback);

function minLength(v: unknown): number | null {
	const n = Math.floor(Number(v));
	return Number.isFinite(n) && n >= 1 ? n : null;
}

/**
 * A complete `SiteInfo` from whatever the server answered: missing or malformed fields take
 * the private-mode defaults, so a partial answer can never break a page.
 */
export function normalizeSite(raw: unknown): SiteInfo {
	const r = (raw && typeof raw === 'object' ? raw : {}) as Partial<Record<keyof SiteInfo, unknown>>;
	const d = DEFAULT_SITE;
	const mode = r.mode === 'hosted' ? 'hosted' : 'private';
	const hosted = mode === 'hosted';
	const payments = (r.payments && typeof r.payments === 'object' ? r.payments : {}) as Record<
		string,
		unknown
	>;
	const name = str(r.siteName, '').trim();
	return {
		mode,
		version: str(r.version, d.version),
		passwordMinLength: minLength(r.passwordMinLength) ?? d.passwordMinLength,
		siteName: name || d.siteName,
		tagline: str(r.tagline, d.tagline),
		heroTitle: str(r.heroTitle, d.heroTitle),
		heroText: str(r.heroText, d.heroText),
		showGithub: bool(r.showGithub, d.showGithub),
		githubUrl: str(r.githubUrl, '') || d.githubUrl,
		contact: str(r.contact, d.contact),
		signupOpen: hosted && bool(r.signupOpen, false),
		demo: hosted && bool(r.demo, false),
		hasTerms: bool(r.hasTerms, false),
		hasPrivacy: bool(r.hasPrivacy, false),
		payments: {
			manual: hosted && bool(payments.manual, false),
			stripe: hosted && bool(payments.stripe, false)
		},
		plans: hosted && Array.isArray(r.plans) ? (r.plans as Plan[]) : [],
		...(typeof r.paymentInstructions === 'string'
			? { paymentInstructions: r.paymentInstructions }
			: {})
	};
}

export type SiteFetchers = {
	site: () => Promise<SiteInfo>;
	meta: () => Promise<Meta>;
};

const TIMEOUT_MS = 8000;

const defaultFetchers: SiteFetchers = {
	site: () => getSite(AbortSignal.timeout(TIMEOUT_MS)),
	meta: () => fetchMeta(AbortSignal.timeout(TIMEOUT_MS))
};

/**
 * Resolves the site facts, never throws: `/site` when it answers, else private-mode defaults
 * with the password minimum from `/meta` (servers before the hosted edition).
 */
export async function fetchSiteInfo(
	fetchers: SiteFetchers = defaultFetchers
): Promise<{ info: SiteInfo; fallback: boolean }> {
	try {
		return { info: normalizeSite(await fetchers.site()), fallback: false };
	} catch {
		/* older server or unreachable: fall through */
	}
	try {
		const m = await fetchers.meta();
		const n = minLength(m.passwordMinLength);
		return {
			info: { ...normalizeSite(null), ...(n ? { passwordMinLength: n } : {}) },
			fallback: true
		};
	} catch {
		return { info: normalizeSite(null), fallback: true };
	}
}

class Site {
	info = $state<SiteInfo>(normalizeSite(null));
	/** true once `load()` finished (with the server's answer or the defaults). */
	loaded = $state(false);
	/** `/site` did not answer: running on private-mode defaults. */
	fallback = $state(false);
	#loading: Promise<void> | null = null;

	get hosted(): boolean {
		return this.info.mode === 'hosted';
	}
	get name(): string {
		return this.info.siteName;
	}
	/** The shortest password the server accepts (default 1: anything non-empty). */
	get passwordMinLength(): number {
		return this.info.passwordMinLength;
	}

	/** A document title: `title('Rooms')` → "Rooms · Sameframe"; `title()` → the site name. */
	title(...parts: (string | null | undefined)[]): string {
		return [...parts.filter(Boolean), this.name].join(' · ');
	}

	/** Loads once; later calls share the first request. Never throws. */
	load(fetchers?: SiteFetchers): Promise<void> {
		this.#loading ??= fetchSiteInfo(fetchers).then(({ info, fallback }) => {
			this.info = info;
			this.fallback = fallback;
			this.loaded = true;
		});
		return this.#loading;
	}

	/** Reads `/site` again (e.g. after buying, the plan list may matter). */
	reload(fetchers?: SiteFetchers): Promise<void> {
		this.#loading = null;
		return this.load(fetchers);
	}
}

export const site = new Site();
