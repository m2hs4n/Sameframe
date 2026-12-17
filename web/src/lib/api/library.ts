import { ApiError, api, buildUrl, seg, toApiError } from './client';
import type {
	CreateFolderBody,
	Folder,
	LibraryFile,
	LibraryListing,
	MediaKind,
	Subtitle,
	SubtitleUpload,
	UpdateFileBody,
	UpdateFolderBody,
	UpdateSubtitleBody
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

/* ---- Subtitles (PROTOCOL §2.6 "Subtitles") ---------------------------------------------- */

/** GET /files/:id/subtitles */
export async function listSubtitles(fileId: string, signal?: AbortSignal): Promise<Subtitle[]> {
	return (await api.get<{ subtitles: Subtitle[] }>(`/files/${seg(fileId)}/subtitles`, { signal }))
		.subtitles;
}

export type SubtitleUploadOptions = {
	/** Decides the format (.srt, .vtt, .ass, .ssa); the language is guessed from it. */
	filename: string;
	label?: string;
	language?: string;
	/** Encoding Standard label overriding the server's detection, e.g. "windows-1256". */
	encoding?: string;
	signal?: AbortSignal;
};

/**
 * POST /files/:id/subtitles — the raw file bytes as the body → 201. Owner, `canManageLibrary`,
 * admin. 413 over 5 MB, 422 no cues, 409 at 32 tracks, 400 unsupported type / encoding.
 */
export async function uploadSubtitle(
	fileId: string,
	body: Blob,
	opts: SubtitleUploadOptions
): Promise<SubtitleUpload> {
	const url = buildUrl(`/files/${seg(fileId)}/subtitles`, {
		filename: opts.filename,
		label: opts.label || undefined,
		language: opts.language || undefined,
		encoding: opts.encoding || undefined
	});
	let res: Response;
	try {
		res = await fetch(url, {
			method: 'POST',
			body,
			headers: { Accept: 'application/json', 'Content-Type': 'application/octet-stream' },
			credentials: 'same-origin',
			signal: opts.signal
		});
	} catch (e) {
		if (e instanceof DOMException && e.name === 'AbortError')
			throw new ApiError(0, 'aborted', 'Request was cancelled.');
		throw new ApiError(
			0,
			'network',
			'Can’t reach the server. Check your connection and try again.'
		);
	}
	if (!res.ok) throw await toApiError(res);
	return (await res.json()) as SubtitleUpload;
}

/** PATCH /subtitles/:id — `language: null` clears the language. */
export async function updateSubtitle(id: string, body: UpdateSubtitleBody): Promise<Subtitle> {
	return (await api.patch<{ subtitle: Subtitle }>(`/subtitles/${seg(id)}`, body)).subtitle;
}

/** PUT /subtitles/:id/encoding — re-decodes an uploaded track with another encoding. */
export const setSubtitleEncoding = (id: string, encoding: string) =>
	api.put<{ subtitle: Subtitle; preview: string[] }>(`/subtitles/${seg(id)}/encoding`, {
		encoding
	});

/** DELETE /subtitles/:id → 204 */
export const deleteSubtitle = (id: string) => api.del(`/subtitles/${seg(id)}`);

/** Plain words for a failed subtitle upload or edit (DESIGN §9.2). */
export function subtitleErrorMessage(e: unknown): string {
	if (e instanceof ApiError) {
		if (e.status === 413) return 'This file is too large. Subtitle files can be at most 5 MB.';
		if (e.status === 422 || e.code === 'no_cues') return 'No subtitles found in this file.';
		if (e.status === 409) return 'This film already has 32 subtitle tracks.';
		return e.message || 'Something went wrong. Please try again.';
	}
	return 'Something went wrong. Please try again.';
}
