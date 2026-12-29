import type { LucideIcon } from '@lucide/svelte';
import CloudDownload from '@lucide/svelte/icons/cloud-download';
import CreditCard from '@lucide/svelte/icons/credit-card';
import FolderOpen from '@lucide/svelte/icons/folder-open';
import Shield from '@lucide/svelte/icons/shield';
import Tv from '@lucide/svelte/icons/tv';
import type { Capability } from '../../session.svelte';

export type NavItem = {
	href: string;
	label: string;
	icon: LucideIcon;
	requires?: Capability;
	/** Only in production mode (PRODUCTION §12.3). */
	productionOnly?: boolean;
};

/**
 * App-shell navigation (DESIGN §4, PRODUCTION §12.3). Items with `requires` appear only with that
 * capability, `productionOnly` ones only in production mode.
 */
export const NAV_ITEMS: NavItem[] = [
	{ href: '/', label: 'Rooms', icon: Tv },
	{ href: '/library', label: 'Library', icon: FolderOpen },
	{ href: '/downloads', label: 'Downloads', icon: CloudDownload, requires: 'download' },
	{ href: '/billing', label: 'Plans', icon: CreditCard, productionOnly: true },
	{ href: '/admin', label: 'Admin', icon: Shield, requires: 'admin' }
];

export function isActive(href: string, pathname: string): boolean {
	return href === '/' ? pathname === '/' : pathname === href || pathname.startsWith(href + '/');
}

/** The items one user sees. */
export function navItems(can: (cap: Capability) => boolean, production: boolean): NavItem[] {
	return NAV_ITEMS.filter(
		(i) => (!i.requires || can(i.requires)) && (!i.productionOnly || production)
	);
}
