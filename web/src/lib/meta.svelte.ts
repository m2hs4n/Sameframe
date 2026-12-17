/**
 * Server facts the UI adapts to, from the public `GET /api/meta` (PROTOCOL §2.1), loaded once.
 * If the request fails the defaults stand: the server still validates every password itself.
 */
import { meta as fetchMeta } from './api/auth';

class ServerMeta {
	/** The shortest password the server accepts (default 1: anything non-empty). */
	passwordMinLength = $state(1);
	#loading: Promise<void> | null = null;

	/** Loads the meta once; later calls share the first request. Never throws. */
	load(): Promise<void> {
		this.#loading ??= fetchMeta()
			.then((m) => {
				const n = Math.floor(Number(m.passwordMinLength));
				if (Number.isFinite(n) && n >= 1) this.passwordMinLength = n;
			})
			.catch(() => {
				/* keep the default */
			});
		return this.#loading;
	}
}

export const serverMeta = new ServerMeta();
