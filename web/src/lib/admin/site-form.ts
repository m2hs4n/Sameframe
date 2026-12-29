/** The admin's Site tab: which settings a group saves, and what it checks first. Pure. */
import type { SiteMode, SiteSettings, SiteSettingsPatch } from '../api/types';
import type { SiteGroup } from './checklist';

type Key = keyof SiteSettings;

const GROUPS: Record<SiteGroup, Key[]> = {
	identity: ['siteName', 'tagline', 'contact'],
	landing: ['heroTitle', 'heroText'],
	signup: ['signupOpen'],
	payments: ['manualPayments', 'paymentInstructions'],
	demo: ['demo'],
	legal: ['terms', 'privacy'],
	github: ['showGithub'],
	guests: ['guestLinks']
};

/** The groups each mode shows (PRODUCTION §8: private mode uses two settings only). */
export function siteGroups(mode: SiteMode): SiteGroup[] {
	return mode === 'private'
		? ['identity', 'guests']
		: ['identity', 'landing', 'signup', 'payments', 'demo', 'legal', 'github'];
}

/** The settings of a group; private mode's Identity is the name alone. */
export function groupKeys(group: SiteGroup, mode: SiteMode): Key[] {
	return mode === 'private' && group === 'identity' ? ['siteName'] : GROUPS[group];
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/** The changed settings of one group, ready to `PATCH`; null = nothing changed. */
export function groupPatch(
	group: SiteGroup,
	mode: SiteMode,
	draft: SiteSettings,
	saved: SiteSettings
): SiteSettingsPatch | null {
	const changed = groupKeys(group, mode).filter((k) => !same(draft[k], saved[k]));
	if (!changed.length) return null;
	return Object.fromEntries(changed.map((k) => [k, draft[k]]));
}

/** `field → message` for what the browser can tell before asking the server. */
export function groupErrors(group: SiteGroup, draft: SiteSettings): Record<string, string> {
	const e: Record<string, string> = {};
	if (group === 'identity' && !draft.siteName.trim()) e.siteName = 'Enter a name.';
	if (group === 'demo' && draft.demo.enabled) {
		const m = draft.demo.media;
		if (!m) e['demo.media'] = 'Choose what the demo plays first.';
		else if (m.kind === 'url' && !/^https?:\/\/\S+$/i.test(m.url)) {
			e['demo.media.url'] = 'Paste a full link starting with http:// or https://';
		}
	}
	return e;
}
