/**
 * Moderation actions on one member (DESIGN §6.5, §8.2), shared by the People tab and the
 * people strip's tile menu, plus the one confirm dialog they both use (ban / transfer).
 */
import Ban from '@lucide/svelte/icons/ban';
import Crown from '@lucide/svelte/icons/crown';
import Gamepad2 from '@lucide/svelte/icons/gamepad-2';
import ListPlus from '@lucide/svelte/icons/list-plus';
import MessageSquare from '@lucide/svelte/icons/message-square';
import MessageSquareOff from '@lucide/svelte/icons/message-square-off';
import Mic from '@lucide/svelte/icons/mic';
import MicOff from '@lucide/svelte/icons/mic-off';
import Shield from '@lucide/svelte/icons/shield';
import ShieldOff from '@lucide/svelte/icons/shield-off';
import UserX from '@lucide/svelte/icons/user-x';
import type { Member, PermName } from '#lib/api';
import type { MenuEntry } from '#lib/ui';
import {
	canManageRoles,
	canModerate,
	canTransfer,
	isPrivileged,
	overrideFor
} from '#lib/room/perms.ts';
import type { RoomStore } from '#lib/room/room.svelte.ts';

class MemberConfirm {
	kind = $state<'ban' | 'transfer'>('ban');
	member = $state<Member | null>(null);
	open = $state(false);

	ask(kind: 'ban' | 'transfer', member: Member) {
		this.kind = kind;
		this.member = member;
		this.open = true;
	}
}

/** The ban / transfer confirmation (rendered once by the room). */
export const memberConfirm = new MemberConfirm();

/** Whether `perm` of `m` can be switched by the current user (plain members only). */
export function canEditPerms(store: RoomStore, m: Member): boolean {
	return !!store.self && canModerate(store.self, m) && !isPrivileged(m);
}

/** Flips one permission; going back to the room default clears the override. */
export function togglePerm(store: RoomStore, m: Member, perm: PermName) {
	const next = !m.perms[perm];
	store.setPerms(m.user.id, {
		[perm]: overrideFor(store.room?.settings, perm, next, m.user.guest)
	});
}

/** Every action the current user may take on `m`, grouped with separators. */
export function memberActions(store: RoomStore, m: Member): MenuEntry[] {
	const me = store.self;
	if (!me) return [];
	const out: MenuEntry[] = [];
	const mod = canModerate(me, m);
	if (mod && !isPrivileged(m)) {
		out.push(
			{
				label: m.perms.control ? 'Don’t allow player control' : 'Allow player control',
				icon: Gamepad2,
				onSelect: () => togglePerm(store, m, 'control')
			},
			{
				label: m.perms.queue ? 'Don’t allow queue editing' : 'Allow queue editing',
				icon: ListPlus,
				onSelect: () => togglePerm(store, m, 'queue')
			},
			{
				label: m.perms.chat ? 'Mute chat' : 'Allow chat',
				icon: m.perms.chat ? MessageSquareOff : MessageSquare,
				onSelect: () => togglePerm(store, m, 'chat')
			}
		);
		if (store.demo) out.splice(1, 1); // the demo's queue is fixed
		if (store.callsAvailable) {
			out.push({
				label: m.perms.call ? 'Don’t allow mic and camera' : 'Allow mic and camera',
				icon: m.perms.call ? MicOff : Mic,
				onSelect: () => togglePerm(store, m, 'call')
			});
		}
	}
	if (canTransfer(me, m)) {
		if (out.length) out.push({ separator: true });
		if (canManageRoles(me, m)) {
			out.push(
				m.role === 'moderator'
					? {
							label: 'Remove moderator',
							icon: ShieldOff,
							onSelect: () => store.setRole(m.user.id, 'member')
						}
					: {
							label: 'Make moderator',
							icon: Shield,
							onSelect: () => store.setRole(m.user.id, 'moderator')
						}
			);
		}
		if (!store.demo) {
			out.push({
				label: 'Transfer ownership…',
				icon: Crown,
				onSelect: () => memberConfirm.ask('transfer', m)
			});
		}
	}
	if (mod) {
		if (out.length) out.push({ separator: true });
		out.push(
			{ label: 'Kick', icon: UserX, danger: true, onSelect: () => store.kick(m.user.id) },
			{ label: 'Ban…', icon: Ban, danger: true, onSelect: () => memberConfirm.ask('ban', m) }
		);
	}
	return out;
}
