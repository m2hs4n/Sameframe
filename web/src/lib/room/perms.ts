/**
 * Room permission helpers (ARCHITECTURE §6.3, PROTOCOL §3.3). The server is the authority;
 * these only decide what the UI offers and how it explains a locked control.
 */
import type {
	Member,
	PermName,
	PermOverrides,
	Perms,
	RoomRole,
	RoomSettings,
	SelfInfo
} from '../api/types';

export type Actor = Pick<SelfInfo, 'userId' | 'role' | 'isAdmin'>;

/** Owner, moderators and admins hold every permission. */
export function isPrivileged(a: { role: RoomRole; isAdmin: boolean }): boolean {
	return a.isAdmin || a.role === 'owner' || a.role === 'moderator';
}

/** Owner-only actions (rename, settings, roles, transfer, delete); admins count as owner. */
export function isOwnerLike(a: { role: RoomRole; isAdmin: boolean }): boolean {
	return a.isAdmin || a.role === 'owner';
}

/** Effective permissions of a member: privileged → all; members → override ?? room default. */
export function effectivePerms(
	m: { role: RoomRole; isAdmin: boolean; overrides: PermOverrides },
	settings: RoomSettings
): Perms {
	if (isPrivileged(m)) return { control: true, queue: true, chat: true, call: true };
	return {
		control: m.overrides.control ?? settings.defaultControl,
		queue: m.overrides.queue ?? settings.defaultQueue,
		chat: m.overrides.chat ?? settings.defaultChat,
		call: m.overrides.call ?? settings.defaultCall
	};
}

/** The room default a permission falls back to when a member has no override. */
export function permDefault(settings: RoomSettings | null | undefined, perm: PermName): boolean {
	if (!settings) return true;
	return {
		control: settings.defaultControl,
		queue: settings.defaultQueue,
		chat: settings.defaultChat,
		call: settings.defaultCall
	}[perm];
}

/**
 * The override to send so that `perm` becomes `allowed` for a member: `null` (follow the
 * room default) when the default already gives that, otherwise the explicit value.
 */
export function overrideFor(
	settings: RoomSettings | null | undefined,
	perm: PermName,
	allowed: boolean
): boolean | null {
	return allowed === permDefault(settings, perm) ? null : allowed;
}

/**
 * Whether `actor` may kick / ban / change permissions of `target`.
 * Nobody acts on themselves or the owner; an admin is only acted on by an admin;
 * moderators only act on plain members.
 */
export function canModerate(
	actor: Actor,
	target: Pick<Member, 'user' | 'role' | 'isAdmin'>
): boolean {
	if (!isPrivileged(actor)) return false;
	if (target.user.id === actor.userId) return false;
	if (target.role === 'owner') return false;
	if (target.isAdmin && !actor.isAdmin) return false;
	if (isOwnerLike(actor)) return true;
	return target.role === 'member' && !target.isAdmin;
}

/** Whether `actor` may transfer ownership to `target` (owner-like, any other member). */
export function canTransfer(actor: Actor, target: Pick<Member, 'user' | 'role'>): boolean {
	return isOwnerLike(actor) && target.user.id !== actor.userId && target.role !== 'owner';
}

/**
 * Whether `actor` may promote / demote `target`: owner-like, and — like every action on a
 * member (server `check_target`) — only an admin may change an admin.
 */
export function canManageRoles(
	actor: Actor,
	target: Pick<Member, 'user' | 'role' | 'isAdmin'>
): boolean {
	return canTransfer(actor, target) && (!target.isAdmin || actor.isAdmin);
}

/** Short explanations for locked controls (DESIGN §1.4). */
export const LOCK_REASON: Record<PermName, string> = {
	control: 'Only people with player control can do this',
	queue: 'Only people who can edit the queue can do this',
	chat: 'Chat is turned off for you in this room',
	call: 'Mic and camera are turned off for you in this room'
};

export const PERM_LABEL: Record<PermName, string> = {
	control: 'Player control',
	queue: 'Queue editing',
	chat: 'Chat',
	call: 'Mic and camera'
};

const ROLE_ORDER: Record<RoomRole, number> = { owner: 0, moderator: 1, member: 2 };

/** Owner → moderators → members, then by name (DESIGN §6.5). */
export function sortMembers(members: Member[]): Member[] {
	return [...members].sort(
		(a, b) =>
			ROLE_ORDER[a.role] - ROLE_ORDER[b.role] ||
			a.user.name.localeCompare(b.user.name, undefined, { sensitivity: 'base' })
	);
}
