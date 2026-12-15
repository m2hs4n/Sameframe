import { api, buildUrl, seg } from './client';
import type {
	CreateFolderBody,
	Folder,
	LibraryFile,
	LibraryListing,
	MediaKind,
	UpdateFileBody,
	UpdateFolderBody
} from './types';

/** GET /library?folder= — omit `folderId` (or pass null) for the root. */
export const listFolder = (folderId: string | null = null, signal?: AbortSignal) =>
	api.get<LibraryListing>('/library', { query: { folder: folderId }, signal });

/** GET /library/search?q=&kind= — q must be at least 2 chars; max 100 results. */
export async function searchLibrary(
	q: string,
	kind?: MediaKind,
	signal?: AbortSignal
): Promise<LibraryFile[]> {
	return (
		await api.get<{ files: LibraryFile[] }>('/library/search', { query: { q, kind }, signal })
	).files;
}

/** GET /library/folders — the whole tree, flat (for pickers). */
export async function listAllFolders(signal?: AbortSignal): Promise<Folder[]> {
	return (await api.get<{ folders: Folder[] }>('/library/folders', { signal })).folders;
}

/** POST /folders → 201. Needs canUpload. Duplicate sibling name → 409. */
export async function createFolder(body: CreateFolderBody): Promise<Folder> {
	return (await api.post<{ folder: Folder }>('/folders', body)).folder;
}

/** PATCH /folders/:id — rename and/or move. */
export async function updateFolder(id: string, body: UpdateFolderBody): Promise<Folder> {
	return (await api.patch<{ folder: Folder }>(`/folders/${seg(id)}`, body)).folder;
}

/** DELETE /folders/:id → 204. Recursive. */
export const deleteFolder = (id: string) => api.del(`/folders/${seg(id)}`);

/** GET /files/:id */
export async function getFile(id: string, signal?: AbortSignal): Promise<LibraryFile> {
	return (await api.get<{ file: LibraryFile }>(`/files/${seg(id)}`, { signal })).file;
}

/** PATCH /files/:id — rename and/or move. */
export async function updateFile(id: string, body: UpdateFileBody): Promise<LibraryFile> {
	return (await api.patch<{ file: LibraryFile }>(`/files/${seg(id)}`, body)).file;
}

/** DELETE /files/:id → 204 */
export const deleteFile = (id: string) => api.del(`/files/${seg(id)}`);

/** POST /files/:id/convert → 202, starts an H.264/AAC transcode. */
export async function convertFile(id: string): Promise<LibraryFile> {
	return (await api.post<{ file: LibraryFile }>(`/files/${seg(id)}/convert`)).file;
}

/** URL helpers for <video src>, <img src> and download links (cookie-authenticated). */
export const fileStreamUrl = (id: string) => buildUrl(`/files/${seg(id)}/stream`);
export const fileThumbUrl = (id: string) => buildUrl(`/files/${seg(id)}/thumb`);
export const fileDownloadUrl = (id: string) => buildUrl(`/files/${seg(id)}/download`);
