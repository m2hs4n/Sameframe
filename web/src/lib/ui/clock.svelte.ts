/** A shared minute-resolution clock so relative times re-render without per-item timers. */
class Clock {
	now = $state(Date.now());
	constructor() {
		if (typeof window === 'undefined') return;
		setInterval(() => (this.now = Date.now()), 30_000);
	}
}

export const clock = new Clock();
