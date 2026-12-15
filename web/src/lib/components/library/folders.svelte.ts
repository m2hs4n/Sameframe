/**
 * Shared cache of the whole folder tree (`GET /library/folders`) for pickers, search result
 * locations and the downloads page. Invalidated by the SSE `folder` event.
 */
import { errorMessage, events, library, type Folder } from '../../api';

class FolderTree {
	folders = $state.raw<Folder[] | null>(null);
	error = $state<string | null>(null);
	loading = $state(false);
	#pending: Promise<void> | null = null;
	#stale = true;
	#subscribed = false;

	/** Loads the tree if it isn't fresh. Safe to call often. */
	load(force = false): Promise<void> {
		this.#subscribe();
		if (!force && !this.#stale && this.folders) return Promise.resolve();
		this.#pending ??= (async () => {
			this.loading = true;
			try {
				this.folders = await library.listAllFolders();
				this.#stale = false;
				this.error = null;
			} catch (e) {
				this.error = errorMessage(e);
			} finally {
				this.loading = false;
				this.#pending = null;
			}
		})();
		return this.#pending;
	}

	/** Mark stale; reload right away if someone already showed it. */
	invalidate() {
		this.#stale = true;
		if (this.folders) void this.load();
	}

	/** Optimistic local update after our own create / rename / move. */
	upsert(folder: Folder) {
		if (!this.folders) return;
		const i = this.folders.findIndex((f) => f.id === folder.id);
		this.folders =
			i === -1 ? [...this.folders, folder] : this.folders.map((f, j) => (j === i ? folder : f));
	}

	#subscribe() {
		if (this.#subscribed || typeof window === 'undefined') return;
		this.#subscribed = true;
		// One long-lived subscription; the shared EventSource stays open while the app runs.
		events.on('folder', () => this.invalidate());
		events.onOpen(({ reconnected }) => reconnected && this.invalidate());
	}
}

export const folderTree = new FolderTree();
