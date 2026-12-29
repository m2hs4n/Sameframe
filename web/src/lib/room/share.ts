/**
 * The public-link switch in the invite popover (PRODUCTION §3.3, §12.4). Pure: what to show for this
 * visitor, room and plan. The server has the last word (`402` / `403` → `denied`).
 */
import type { Limits, Plan, SiteMode } from '../api/types';

export type PublicLinkInput = {
	mode: SiteMode;
	/** Private mode: the site setting `guestLinks`; null = not known to this visitor. */
	guestLinks: boolean | null;
	/** Owner or admin: only they may change the room. */
	ownerLike: boolean;
	demo: boolean;
	/** The visitor owns the room: their own plan decides. */
	isOwner: boolean;
	isAdmin: boolean;
	/** The visitor's limits; null = unlimited, undefined = not loaded. */
	limits: Pick<Limits, 'publicLinks'> | null | undefined;
	/** `settings.guestAccess` */
	on: boolean;
	/** The link from `RoomInfo.guestLink`. */
	link: string | null;
	/** Visible plans, to say which ones include links. */
	plans: Pick<Plan, 'name' | 'publicLinks'>[];
	/** The server refused to switch it on. */
	denied?: { plan: boolean; message: string } | null;
};

export type PublicLinkState =
	| { shown: false }
	| {
			shown: true;
			on: boolean;
			/** The switch cannot be moved. */
			disabled: boolean;
			/** Why it is disabled, or why an enabled link does not work right now. */
			reason: string | null;
			/** Offer the way to the plans. */
			seePlans: boolean;
			/** Path of the working link. */
			link: string | null;
	  };

/** "Included in Movie night and Film club." */
export function plansWithLinks(plans: Pick<Plan, 'name' | 'publicLinks'>[]): string {
	const names = plans.filter((p) => p.publicLinks).map((p) => p.name);
	if (!names.length) return 'No plan on offer includes them right now.';
	const last = names[names.length - 1];
	const list = names.length > 1 ? `${names.slice(0, -1).join(', ')} and ${last}` : last;
	return `Included in ${list}.`;
}

export function publicLinkState(i: PublicLinkInput): PublicLinkState {
	if (!i.ownerLike || i.demo) return { shown: false };

	if (i.mode === 'private') {
		// Not offered unless the admin allowed it; a room that has it on can still switch it off.
		if (i.guestLinks !== true && !i.on) return { shown: false };
		const denied = !i.on && !!i.denied;
		return {
			shown: true,
			on: i.on,
			disabled: denied,
			reason: denied
				? i.denied!.message
				: i.on && !i.link
					? 'The administrator switched public links off, so this link doesn’t work right now.'
					: null,
			seePlans: false,
			link: i.on ? i.link : null
		};
	}

	const ownPlanLacksIt = i.isOwner && !i.isAdmin && !!i.limits && !i.limits.publicLinks;
	const lacking = ownPlanLacksIt || (!!i.denied && i.denied.plan) || (i.on && !i.link);
	let reason: string | null = null;
	if (lacking) {
		const whose = i.isOwner ? 'Your plan' : 'The owner’s plan';
		reason = `${whose} doesn’t include public links. ${plansWithLinks(i.plans)}`;
	} else if (i.denied) {
		reason = i.denied.message;
	}
	return {
		shown: true,
		on: i.on,
		// Switching it off is always possible.
		disabled: !i.on && !!reason,
		reason,
		seePlans: lacking && i.isOwner,
		link: i.on ? i.link : null
	};
}
