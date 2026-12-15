import type { MenuEntry } from '../../ui';
import type { Folder, LibraryFile } from '../../api/types';
import type { Sort, SortKey } from './library';

/** Selection keys: `d:<folderId>` / `f:<fileId>`. */
export const folderKey = (id: string) => `d:${id}`;
export const fileKey = (id: string) => `f:${id}`;

/** What the grid and list views need from the page. */
export type ViewProps = {
	folders: Folder[];
	files: LibraryFile[];
	/** Selected keys (folderKey / fileKey). */
	selected: Set<string>;
	/** Whether this key may be selected (only items the user can manage). */
	selectable: (key: string) => boolean;
	ontoggle: (key: string, opts?: { range?: boolean }) => void;
	folderMenu: (folder: Folder) => MenuEntry[];
	fileMenu: (file: LibraryFile) => MenuEntry[];
	onopen: (file: LibraryFile) => void;
	/** Item to scroll to and flash (from `?file=`). */
	highlight?: string | null;
	/** Show where each file lives (search results). */
	locate?: (file: LibraryFile) => string | null;
	sort: Sort;
	onsort: (key: SortKey) => void;
};
