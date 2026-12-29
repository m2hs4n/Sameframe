import { describe, expect, it } from 'vitest';
import { ApiError } from './api/client';
import type { SiteInfo } from './api/types';
import { DEFAULT_SITE, fetchSiteInfo, GITHUB_URL, normalizeSite, productName } from './site.svelte';

const production: SiteInfo = {
	mode: 'production',
	edition: 'production',
	version: '0.2.0',
	passwordMinLength: 8,
	siteName: 'Cinema Club',
	tagline: 'Films with friends.',
	heroTitle: '',
	heroText: '',
	showGithub: false,
	githubUrl: GITHUB_URL,
	contact: 'hello@example.com',
	signupOpen: true,
	demo: true,
	hasTerms: true,
	hasPrivacy: false,
	payments: { manual: true, stripe: false },
	plans: []
};

describe('normalizeSite', () => {
	it('keeps a complete production answer', () => {
		expect(normalizeSite(production)).toEqual(production);
	});
	it('fills what is missing with private-mode defaults', () => {
		const s = normalizeSite({ mode: 'private', siteName: 'Home' });
		expect(s).toMatchObject({
			mode: 'private',
			siteName: 'Home',
			passwordMinLength: 1,
			signupOpen: false,
			plans: [],
			payments: { manual: false, stripe: false }
		});
	});
	it('never offers sign-up, demo, payments or plans in private mode', () => {
		const s = normalizeSite({
			...production,
			mode: 'private',
			plans: [{ id: 'x' }]
		});
		expect(s.signupOpen).toBe(false);
		expect(s.demo).toBe(false);
		expect(s.payments).toEqual({ manual: false, stripe: false });
		expect(s.plans).toEqual([]);
	});
	it('reads a server that names no edition as self-hosted', () => {
		expect(normalizeSite({ mode: 'private' }).edition).toBe('self-hosted');
		expect(normalizeSite({ mode: 'private', edition: 'production' }).edition).toBe('production');
		expect(productName('self-hosted')).toBe('Sameframe');
		expect(productName('production')).toBe('Sameframe Production');
	});
	it('rejects junk: unknown mode, blank name, bad minimum', () => {
		const s = normalizeSite({ mode: 'evil', siteName: '   ', passwordMinLength: -3 });
		expect(s.mode).toBe('private');
		expect(s.siteName).toBe('Sameframe');
		expect(s.passwordMinLength).toBe(1);
		expect(normalizeSite(null)).toEqual({ ...DEFAULT_SITE });
	});
});

describe('fetchSiteInfo', () => {
	it('uses /site when it answers', async () => {
		const r = await fetchSiteInfo({
			site: () => Promise.resolve(production),
			meta: () => Promise.reject(new Error('not called'))
		});
		expect(r.fallback).toBe(false);
		expect(r.info.mode).toBe('production');
	});
	it('falls back to private mode with the /meta password minimum (older server)', async () => {
		const r = await fetchSiteInfo({
			site: () => Promise.reject(new ApiError(404, 'not_found', 'Not found')),
			meta: () => Promise.resolve({ version: '0.1.0', passwordMinLength: 6 })
		});
		expect(r.fallback).toBe(true);
		expect(r.info).toMatchObject({ mode: 'private', siteName: 'Sameframe', passwordMinLength: 6 });
	});
	it('falls back to the plain defaults when nothing answers', async () => {
		const fail = () => Promise.reject(new ApiError(0, 'network', 'offline'));
		const r = await fetchSiteInfo({ site: fail, meta: fail });
		expect(r.fallback).toBe(true);
		expect(r.info).toEqual({ ...DEFAULT_SITE });
	});
});
