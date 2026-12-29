/**
 * Collects what must never happen on any page: Content-Security-Policy violations, page errors,
 * console errors, failed requests and unexpected HTTP errors of our own API. Used by the walks
 * against the backend serving the built SPA (prod-walk.spec.ts, production.spec.ts).
 */
import type { BrowserContext, Page, Request } from '@playwright/test';
import { env } from './helpers';

const origin = new URL(env.base).origin;

/** `[path, status]` of an answer that belongs to the scenario. */
export type Expected = [RegExp, number];

export type Problems = {
	csp: string[];
	other: string[];
	/** Prefix of what is recorded from now on. */
	step: string;
	/** Non-2xx answers of our own API that are fine. */
	expected: Expected[];
};

export function newProblems(expected: Expected[]): Problems {
	return { csp: [], other: [], step: 'start', expected };
}

function isAborted(r: Request, failure: string) {
	// Media elements and hls.js cancel range/segment requests whenever they seek or switch;
	// navigations and reloads cancel the SSE stream.
	return (
		failure.includes('ERR_ABORTED') &&
		(['media', 'xhr', 'fetch', 'other'].includes(r.resourceType()) ||
			new URL(r.url()).pathname === '/api/events')
	);
}

/** Watches every page of `ctx`; call before the first page is opened. */
export async function watch(ctx: BrowserContext, p: Problems) {
	await ctx.exposeBinding('__reportCsp', ({ frame }, v: string) => {
		p.csp.push(`[${p.step}] ${v} (in ${frame.url()})`);
	});
	await ctx.addInitScript(() => {
		document.addEventListener('securitypolicyviolation', (e) => {
			const w = window as unknown as { __reportCsp?: (v: string) => void };
			w.__reportCsp?.(
				`${e.effectiveDirective} blocked ${e.blockedURI || '(inline)'} at ${e.sourceFile}:${e.lineNumber} sample=${e.sample}`
			);
		});
	});
	const attach = (page: Page) => {
		page.on('pageerror', (e) => p.other.push(`[${p.step}] pageerror: ${e.message}`));
		page.on('console', (m) => {
			const text = m.text();
			if (/Refused to|Content.Security.Policy/i.test(text)) {
				p.csp.push(`[${p.step}] console: ${text}`);
				return;
			}
			if (m.type() !== 'error') return;
			const url = m.location().url ?? '';
			// Third-party frames (the YouTube embed) log their own noise; ours is what counts.
			if (url && !url.startsWith(origin)) return;
			// The browser logs every failed response; those are judged below by status.
			if (/Failed to load resource/.test(text)) return;
			p.other.push(`[${p.step}] console.error: ${text}`);
		});
		page.on('requestfailed', (r) => {
			const failure = r.failure()?.errorText ?? '';
			if (isAborted(r, failure)) return;
			if (!r.url().startsWith(origin) && !r.url().startsWith(env.media)) return;
			p.other.push(`[${p.step}] request failed: ${r.method()} ${r.url()} ${failure}`);
		});
		page.on('response', (r) => {
			if (!r.url().startsWith(origin) || r.status() < 400) return;
			const path = new URL(r.url()).pathname;
			if (p.expected.some(([re, s]) => re.test(path) && s === r.status())) return;
			p.other.push(`[${p.step}] HTTP ${r.status()} ${r.request().method()} ${path}`);
		});
	};
	ctx.on('page', attach);
}
