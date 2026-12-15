/**
 * Pure helpers for the library pages (DESIGN §5.4): rights, sorting, folder tree, labels.
 */
import type { Folder, LibraryFile, User } from '../../api/types';
import { userCan } from '../../session.svelte';

/* ------------------------------------------------------------------ rights ---------- */

/** Rename / move / delete / convert: owner, `canManageLibrary` or admin (ARCHITECTURE §8). */
export function canManageFile(user: User | null | undefined, file: LibraryFile): boolean {
	if (!user) return false;
	return userCan(user, 'manageLibrary') || file.owner?.id === user.id;
}

/** Folders: creator, `canManageLibrary` or admin (PROTOCOL §2.6). */
export function canManageFolder(user: User | null | undefined, folder: Folder): boolean {
	if (!user) return false;
	return userCan(user, 'manageLibrary') || folder.createdBy?.id === user.id;
}

/* ------------------------------------------------------------------ sorting --------- */

export type SortKey = 'name' | 'size' | 'date';
export type SortDir = 'asc' | 'desc';
export type Sort = { key: SortKey; dir: SortDir };

const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });

export function sortFiles(files: LibraryFile[], sort: Sort): LibraryFile[] {
	const sign = sort.dir === 'asc' ? 1 : -1;
	return [...files].sort((a, b) => {
		let d = 0;
		if (sort.key === 'size') d = a.size - b.size;
		else if (sort.key === 'date') d = a.createdAt - b.createdAt;
		if (d === 0) d = collator.compare(a.name, b.name);
		return d * sign;
	});
}

/** Folders have no size: they sort by name for "size", by date for "date". */
export function sortFolders(folders: Folder[], sort: Sort): Folder[] {
	const sign = sort.dir === 'asc' ? 1 : -1;
	return [...folders].sort((a, b) => {
		let d = sort.key === 'date' ? a.createdAt - b.createdAt : 0;
		if (d === 0) d = collator.compare(a.name, b.name);
		return d * sign;
	});
}

/** Natural default direction when switching to a column. */
export function defaultDir(key: SortKey): SortDir {
	return key === 'name' ? 'asc' : 'desc';
}

/* ------------------------------------------------------------------ folder tree ----- */

export type TreeNode = { folder: Folder; children: TreeNode[]; depth: number };

/** Builds the tree from the flat list of `GET /library/folders` (children sorted by name). */
export function buildTree(folders: Folder[]): TreeNode[] {
	const byParent = new Map<string | null, Folder[]>();
	const ids = new Set(folders.map((f) => f.id));
	for (const f of folders) {
		// Orphans (parent unknown) are shown at the root rather than lost.
		const p = f.parentId !== null && ids.has(f.parentId) ? f.parentId : null;
		let list = byParent.get(p);
		if (!list) byParent.set(p, (list = []));
		list.push(f);
	}
	const seen = new Set<string>();
	const walk = (parent: string | null, depth: number): TreeNode[] =>
		(byParent.get(parent) ?? [])
			.sort((a, b) => collator.compare(a.name, b.name))
			.filter((f) => !seen.has(f.id) && seen.add(f.id))
			.map((folder) => ({ folder, depth, children: walk(folder.id, depth + 1) }));
	return walk(null, 0);
}

/** Ids of `rootIds` and everything below them. */
export function descendantIds(folders: Folder[], rootIds: Iterable<string>): Set<string> {
	const out = new Set<string>(rootIds);
	let grew = true;
	while (grew) {
		grew = false;
		for (const f of folders) {
			if (f.parentId !== null && out.has(f.parentId) && !out.has(f.id)) {
				out.add(f.id);
				grew = true;
			}
		}
	}
	return out;
}

/** Ancestors of a folder from the root down to the folder itself. */
export function folderPath(folders: Folder[], id: string | null): Folder[] {
	if (id === null) return [];
	const byId = new Map(folders.map((f) => [f.id, f]));
	const path: Folder[] = [];
	let cur = byId.get(id);
	const guard = new Set<string>();
	while (cur && !guard.has(cur.id)) {
		guard.add(cur.id);
		path.unshift(cur);
		cur = cur.parentId === null ? undefined : byId.get(cur.parentId);
	}
	return path;
}

/** `Library / Movies / 2024` */
export function folderLabel(folders: Folder[], id: string | null, root = 'Library'): string {
	return [root, ...folderPath(folders, id).map((f) => f.name)].join(' / ');
}

/* ------------------------------------------------------------------ labels ---------- */

export function extension(name: string): string {
	const i = name.lastIndexOf('.');
	return i > 0 && i < name.length - 1 ? name.slice(i + 1).toLowerCase() : '';
}

/** Range of the base name (without extension), for selecting it in a rename field. */
export function baseNameRange(name: string): [number, number] {
	const i = name.lastIndexOf('.');
	return [0, i > 0 ? i : name.length];
}

const CODECS: Record<string, string> = {
	h264: 'H.264',
	avc1: 'H.264',
	hevc: 'HEVC',
	h265: 'HEVC',
	vp8: 'VP8',
	vp9: 'VP9',
	av1: 'AV1',
	aac: 'AAC',
	mp3: 'MP3',
	opus: 'Opus',
	vorbis: 'Vorbis',
	flac: 'FLAC',
	ac3: 'AC-3',
	eac3: 'E-AC-3',
	dts: 'DTS',
	truehd: 'TrueHD',
	mpeg4: 'MPEG-4',
	pcm_s16le: 'PCM',
	pcm_s24le: 'PCM'
};

export function codecLabel(codec: string | null): string | null {
	if (!codec) return null;
	return CODECS[codec.toLowerCase()] ?? codec.toUpperCase();
}

/** Short type for the list column: `MP4`, `MKV`, `MP3`. */
export function typeLabel(file: LibraryFile): string {
	const ext = extension(file.name);
	if (ext) return ext.toUpperCase();
	const c = file.container?.split(',')[0];
	if (c) return c.toUpperCase();
	return file.kind === 'audio' ? 'Audio' : 'Video';
}

/** `1920×1080` or a common name. */
export function resolutionLabel(file: LibraryFile): string | null {
	if (!file.width || !file.height) return null;
	const p = Math.min(file.width, file.height);
	const named =
		p >= 2160 ? '4K' : p >= 1440 ? '1440p' : p >= 1080 ? '1080p' : p >= 720 ? '720p' : null;
	return named ? `${file.width}×${file.height} (${named})` : `${file.width}×${file.height}`;
}

/** Hostname of a URL without `www.`, or the input if it isn't a URL. */
export function siteOf(url: string): string {
	try {
		return new URL(url).hostname.replace(/^www\./, '');
	} catch {
		return url;
	}
}

/** Files dragged in from the OS (not text, links or in-page elements). */
export function isFileDrag(e: DragEvent): boolean {
	const types = e.dataTransfer?.types;
	return !!types && Array.from(types).includes('Files');
}

/** Plain files from a drop, skipping directories (which arrive as empty "files"). */
export function droppedFiles(dt: DataTransfer): File[] {
	const out: File[] = [];
	const items = Array.from(dt.items ?? []);
	if (items.length) {
		for (const item of items) {
			if (item.kind !== 'file') continue;
			const entry = item.webkitGetAsEntry?.();
			if (entry && entry.isDirectory) continue;
			const f = item.getAsFile();
			if (f) out.push(f);
		}
		return out;
	}
	return Array.from(dt.files ?? []);
}
