/**
 * Svelte attachment: long-press on touch (500 ms, cancelled by moving > 10 px).
 * The click that follows a long-press is swallowed so it doesn't also activate the item.
 *
 * `<div {@attach longpress(() => select(item))}>`
 */
import type { Attachment } from 'svelte/attachments';

const DELAY = 500;
const SLOP = 10;

export function longpress(fn: () => void, enabled = true): Attachment<HTMLElement> {
	return (node) => {
		if (!enabled) return;
		let timer: ReturnType<typeof setTimeout> | null = null;
		let x = 0;
		let y = 0;
		let fired = false;

		const cancel = () => {
			if (timer) clearTimeout(timer);
			timer = null;
		};
		const down = (e: PointerEvent) => {
			if (e.pointerType !== 'touch') return;
			fired = false;
			x = e.clientX;
			y = e.clientY;
			cancel();
			timer = setTimeout(() => {
				timer = null;
				fired = true;
				navigator.vibrate?.(10);
				fn();
			}, DELAY);
		};
		const move = (e: PointerEvent) => {
			if (timer && Math.hypot(e.clientX - x, e.clientY - y) > SLOP) cancel();
		};
		const click = (e: MouseEvent) => {
			if (fired) {
				fired = false;
				e.preventDefault();
				e.stopPropagation();
			}
		};
		// The OS context menu (image / link callout) would fight the long-press.
		const menu = (e: Event) => {
			if (fired || timer) e.preventDefault();
		};

		node.addEventListener('pointerdown', down);
		node.addEventListener('pointermove', move);
		node.addEventListener('pointerup', cancel);
		node.addEventListener('pointercancel', cancel);
		node.addEventListener('click', click, true);
		node.addEventListener('contextmenu', menu);
		return () => {
			cancel();
			node.removeEventListener('pointerdown', down);
			node.removeEventListener('pointermove', move);
			node.removeEventListener('pointerup', cancel);
			node.removeEventListener('pointercancel', cancel);
			node.removeEventListener('click', click, true);
			node.removeEventListener('contextmenu', menu);
		};
	};
}
