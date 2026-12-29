/** Which ways out a full-page room state offers (DESIGN §6.7, PRODUCTION §12.4). */
import type { GoneReason } from './room.svelte';

export type GoneActions = {
	/** Label of the button that tries the room again, or null. */
	rejoin: string | null;
	plans: boolean;
	signIn: boolean;
	signUp: boolean;
	/** "Back to rooms": guests have no rooms page. */
	rooms: boolean;
};

export function goneActions(
	reason: GoneReason,
	{ guest, owner, canSignUp }: { guest: boolean; owner: boolean; canSignUp: boolean }
): GoneActions {
	let rejoin: string | null = null;
	if (reason === 'full') rejoin = 'Try again';
	else if (reason === 'left') rejoin = 'Join again';
	else if (reason === 'too_many_connections' || (reason === 'kick' && !guest)) rejoin = 'Rejoin';
	return {
		rejoin,
		plans: !guest && ((reason === 'suspended' && owner) || reason === 'plan_required'),
		signIn: !guest && reason === 'signed_out',
		signUp: guest && canSignUp,
		rooms: !guest
	};
}
