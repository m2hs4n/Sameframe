/**
 * Toast queue (DESIGN §3): max 3 visible, newest at the bottom.
 *
 * ```ts
 * toast.success('Link copied');
 * toast.error(errorMessage(e));
 * toast.show('Upload permission removed', { action: { label: 'Undo', onClick: undo } });
 * ```
 */

export type ToastTone = 'neutral' | 'success' | 'error' | 'info' | 'warn';

export type ToastAction = { label: string; onClick: () => void };

export type ToastItem = {
	id: number;
	message: string;
	tone: ToastTone;
	action?: ToastAction;
	duration: number;
};

export type ToastOptions = { tone?: ToastTone; action?: ToastAction; duration?: number };

const MAX_VISIBLE = 3;
let nextId = 1;

class Toasts {
	items = $state<ToastItem[]>([]);
	#timers = new Map<number, ReturnType<typeof setTimeout>>();

	show(message: string, opts: ToastOptions = {}): number {
		const id = nextId++;
		const duration = opts.duration ?? (opts.action ? 6000 : opts.tone === 'error' ? 6000 : 3500);
		this.items = [
			...this.items,
			{ id, message, tone: opts.tone ?? 'neutral', action: opts.action, duration }
		];
		while (this.items.length > MAX_VISIBLE) this.dismiss(this.items[0].id);
		this.#schedule(id, duration);
		return id;
	}

	success = (message: string, opts?: Omit<ToastOptions, 'tone'>) =>
		this.show(message, { ...opts, tone: 'success' });
	error = (message: string, opts?: Omit<ToastOptions, 'tone'>) =>
		this.show(message, { ...opts, tone: 'error' });
	info = (message: string, opts?: Omit<ToastOptions, 'tone'>) =>
		this.show(message, { ...opts, tone: 'info' });
	warn = (message: string, opts?: Omit<ToastOptions, 'tone'>) =>
		this.show(message, { ...opts, tone: 'warn' });

	dismiss(id: number) {
		clearTimeout(this.#timers.get(id));
		this.#timers.delete(id);
		this.items = this.items.filter((t) => t.id !== id);
	}

	/** Pause auto-dismiss while hovered/focused. */
	hold(id: number) {
		clearTimeout(this.#timers.get(id));
		this.#timers.delete(id);
	}

	release(id: number) {
		const t = this.items.find((x) => x.id === id);
		if (t) this.#schedule(id, 2500);
	}

	#schedule(id: number, ms: number) {
		if (ms <= 0 || !Number.isFinite(ms)) return;
		this.#timers.set(
			id,
			setTimeout(() => this.dismiss(id), ms)
		);
	}
}

export const toast = new Toasts();
