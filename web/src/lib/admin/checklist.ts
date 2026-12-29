/** The setup checklist on the hosted Overview (HOSTED §12.5). Pure. */
import type { SiteInfo, SiteSettings } from '../api/types';

export type AdminTab = 'overview' | 'users' | 'plans' | 'orders' | 'codes' | 'invites' | 'site';
export type SiteGroup =
	'identity' | 'landing' | 'signup' | 'payments' | 'demo' | 'legal' | 'github' | 'guests';

export type CheckItem = {
	key: 'address' | 'plans' | 'payments' | 'demo' | 'legal';
	label: string;
	done: boolean;
	/** What to do while it is not done. */
	hint: string;
	/** Where it is fixed; null = outside the app (the server's configuration). */
	fix: { tab: AdminTab; group?: SiteGroup } | null;
};

const LOCAL = /^(localhost|.*\.localhost|127\.[\d.]+|\[?::1\]?|0\.0\.0\.0)$/i;

/**
 * The server does not report SAMEFRAME_PUBLIC_URL. What the page can honestly tell is whether
 * it was itself opened at a public https address.
 */
export function onPublicAddress(loc: { protocol: string; hostname: string }): boolean {
	return loc.protocol === 'https:' && !LOCAL.test(loc.hostname);
}

export function setupChecklist(i: {
	site: Pick<SiteInfo, 'plans' | 'payments'>;
	settings: Pick<
		SiteSettings,
		'paymentInstructions' | 'manualPayments' | 'demo' | 'terms' | 'privacy'
	>;
	location: { protocol: string; hostname: string };
}): CheckItem[] {
	const { settings: s, site } = i;
	const manual = s.manualPayments && !!s.paymentInstructions.trim();
	return [
		{
			key: 'address',
			label: 'Opened at a public https address',
			done: onPublicAddress(i.location),
			hint: 'Put an https proxy in front of the server and set SAMEFRAME_PUBLIC_URL to that address.',
			fix: null
		},
		{
			key: 'plans',
			label: 'At least one visible plan',
			done: site.plans.length > 0,
			hint: 'Without a plan there is nothing to buy, and accounts can only watch the demo.',
			fix: { tab: 'plans' }
		},
		{
			key: 'payments',
			label: 'A way to pay',
			done: manual || site.payments.stripe,
			hint: 'Write how people pay you, or set up Stripe in the server’s configuration.',
			fix: { tab: 'site', group: 'payments' }
		},
		{
			key: 'demo',
			label: 'A demo film',
			done: s.demo.enabled && s.demo.media !== null,
			hint: 'Visitors can try watching together before they buy.',
			fix: { tab: 'site', group: 'demo' }
		},
		{
			key: 'legal',
			label: 'Terms and privacy',
			done: !!s.terms.trim() && !!s.privacy.trim(),
			hint: 'Both are linked from the footer and the sign-up page.',
			fix: { tab: 'site', group: 'legal' }
		}
	];
}
