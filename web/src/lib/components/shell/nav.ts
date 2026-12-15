import type { LucideIcon } from '@lucide/svelte';
import CloudDownload from '@lucide/svelte/icons/cloud-download';
import FolderOpen from '@lucide/svelte/icons/folder-open';
import Shield from '@lucide/svelte/icons/shield';
import Tv from '@lucide/svelte/icons/tv';
import type { Capability } from '../../session.svelte';

export type NavItem = { href: string; label: string; icon: LucideIcon; requires?: Capability };

/** App-shell navigation (DESIGN §4). Items with `requires` appear only with that capability. */
export const NAV_ITEMS: NavItem[] = [
	{ href: '/', label: 'Rooms', icon: Tv },
	{ href: '/library', label: 'Library', icon: FolderOpen },
	{ href: '/downloads', label: 'Downloads', icon: CloudDownload, requires: 'download' },
	{ href: '/admin', label: 'Admin', icon: Shield, requires: 'admin' }
];

export function isActive(href: string, pathname: string): boolean {
	return href === '/' ? pathname === '/' : pathname === href || pathname.startsWith(href + '/');
}
