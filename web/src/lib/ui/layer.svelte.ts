/**
 * Where floating UI (menus, popovers, sheets, tooltips, dialogs) is portaled: `body`, except
 * while the player is fullscreen (Fullscreen API) or fills the window (CSS fallback). Then it is
 * the player box — in the fill fallback a panel in `body` would open behind the player, and in
 * real fullscreen only the fullscreen element and what is inside it are shown at all.
 *
 * One z-index scale: page chrome ≤ z-30, scrims z-40, floating panels z-50, the player when it
 * fills the window z-[60] (with the panels portaled inside it, above its controls).
 */
class Layer {
	/** The element floating UI goes into instead of `body` (null = `body`). */
	host = $state<HTMLElement | null>(null);
}

export const layer = new Layer();

/** The `to` of every portal. */
export function portalTarget(): HTMLElement | string {
	return layer.host ?? 'body';
}
