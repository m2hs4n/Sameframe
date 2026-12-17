/**
 * Library / downloads fixtures (PROTOCOL.md types) for the mock server.
 * Not shipped in the app bundle.
 */
import type { DownloadJob, Folder, LibraryFile, UserRef } from '../src/lib/api/types.ts';

const NOW = Date.now();
const MIN = 60_000;
const HOUR = 60 * MIN;
const DAY = 24 * HOUR;
const GB = 1024 ** 3;
const MB = 1024 ** 2;

export const refs: Record<string, UserRef> = {
	admin: { id: 'u_admin', name: 'Mohsen', avatarColor: '#ffb224' },
	sam: { id: 'u_sam', name: 'Sam Rivera', avatarColor: '#46a758' },
	kai: { id: 'u_kai', name: 'Kai Nakamura-Whitfield the Third', avatarColor: '#d6409f' }
};

const folder = (
	id: string,
	parentId: string | null,
	name: string,
	by: UserRef,
	ago: number
): Folder => ({ id, parentId, name, createdBy: by, createdAt: NOW - ago });

export function folders(): Folder[] {
	return [
		folder('fMovies00000001', null, 'Movies', refs.admin, 40 * DAY),
		folder('fMovies2024xxx1', 'fMovies00000001', '2024', refs.admin, 30 * DAY),
		folder('fClassics00001', 'fMovies00000001', 'Classics', refs.sam, 20 * DAY),
		folder('fAnime00000001', null, 'Anime', refs.kai, 25 * DAY),
		folder('fMusic00000001', null, 'Music', refs.sam, 10 * DAY),
		folder(
			'fHomeVideos0001',
			null,
			'Home videos from the summer trip to the coast — unsorted',
			refs.sam,
			3 * DAY
		),
		folder('fEmpty00000001', 'fMovies2024xxx1', 'Empty for now', refs.admin, 2 * DAY)
	];
}

type FileInit = Partial<LibraryFile> & Pick<LibraryFile, 'id' | 'name'>;

export function file(init: FileInit): LibraryFile {
	const audio = /\.(mp3|m4a|flac|opus|ogg|wav)$/i.test(init.name);
	return {
		folderId: null,
		subtitles: [],
		size: 1.4 * GB,
		mime: audio ? 'audio/mpeg' : 'video/mp4',
		kind: audio ? 'audio' : 'video',
		duration: audio ? 214.6 : 6130.2,
		width: audio ? null : 1920,
		height: audio ? null : 1080,
		videoCodec: audio ? null : 'h264',
		audioCodec: audio ? 'mp3' : 'aac',
		container: audio ? 'mp3' : 'mov,mp4,m4a,3gp,3g2,mj2',
		compat: 'ok',
		status: 'ready',
		error: null,
		thumbnail: `/api/files/${init.id}/thumb?v=1`,
		owner: refs.admin,
		source: 'upload',
		sourceUrl: null,
		createdAt: NOW - 5 * DAY,
		...init
	};
}

export function files(): LibraryFile[] {
	return [
		file({
			id: 'bigbuckbunny001',
			name: 'Big Buck Bunny (2008).mp4',
			size: 1.9 * GB,
			duration: 596.5,
			width: 3840,
			height: 2160,
			createdAt: NOW - 2 * HOUR
		}),
		file({
			id: 'sintel000000001',
			name: 'Sintel — the director’s cut with a really long title that wraps onto two lines and then some more.mkv',
			size: 2.3 * GB,
			duration: 888,
			container: 'matroska,webm',
			createdAt: NOW - 1 * DAY,
			owner: refs.sam
		}),
		file({
			id: 'tears0000000001',
			name: 'Tears of Steel.mkv',
			size: 4.1 * GB,
			duration: 734,
			videoCodec: 'hevc',
			audioCodec: 'ac3',
			compat: 'transcode',
			container: 'matroska,webm',
			createdAt: NOW - 3 * DAY
		}),
		file({
			id: 'processing00001',
			name: 'Cosmos Laundromat.mp4',
			size: 812 * MB,
			duration: null,
			width: null,
			height: null,
			status: 'processing',
			thumbnail: null,
			createdAt: NOW - 3 * MIN
		}),
		file({
			id: 'failed000000001',
			name: 'notes-from-meeting.pdf',
			size: 2.1 * MB,
			mime: 'application/pdf',
			duration: null,
			width: null,
			height: null,
			videoCodec: null,
			audioCodec: null,
			container: null,
			status: 'failed',
			error: 'This is not a playable audio or video file.',
			thumbnail: null,
			createdAt: NOW - 20 * MIN,
			owner: refs.sam
		}),
		file({
			id: 'rainycafe000001',
			name: 'Rainy café — 2 hour mix.mp3',
			size: 164 * MB,
			duration: 7212,
			thumbnail: null,
			createdAt: NOW - 6 * DAY,
			owner: refs.kai
		}),
		file({
			id: 'elephants000001',
			name: 'Elephants Dream.mp4',
			folderId: 'fMovies00000001',
			size: 640 * MB,
			duration: 654,
			source: 'download',
			sourceUrl: 'https://archive.org/details/ElephantsDream',
			createdAt: NOW - 8 * DAY
		}),
		file({
			id: 'spring000000001',
			name: 'Spring.mp4',
			folderId: 'fMovies2024xxx1',
			size: 320 * MB,
			duration: 464,
			createdAt: NOW - 9 * DAY
		}),
		file({
			id: 'lofi00000000001',
			name: 'Lo-fi beats to study to.mp3',
			folderId: 'fMusic00000001',
			size: 9.8 * MB,
			duration: 245,
			owner: refs.sam,
			createdAt: NOW - 10 * DAY
		})
	];
}

const job = (init: Partial<DownloadJob> & Pick<DownloadJob, 'id' | 'url'>): DownloadJob => ({
	title: null,
	thumbnail: null,
	folderId: null,
	quality: '1080',
	subtitles: true,
	status: 'queued',
	progress: 0,
	speed: null,
	eta: null,
	error: null,
	fileId: null,
	startAt: null,
	createdBy: refs.admin,
	createdAt: NOW - HOUR,
	startedAt: null,
	finishedAt: null,
	...init
});

export function downloads(): DownloadJob[] {
	const tonight = new Date();
	tonight.setHours(23, 30, 0, 0);
	if (tonight.getTime() < NOW) tonight.setTime(tonight.getTime() + DAY);
	return [
		job({
			id: 'jDownloading001',
			url: 'https://www.youtube.com/watch?v=aqz-KE-bpKQ',
			title: 'Big Buck Bunny 60fps 4K — Official Blender Foundation Short Film',
			thumbnail: '/thumbs/yt1.svg',
			folderId: 'fMovies00000001',
			status: 'downloading',
			progress: 0.42,
			speed: 3.1 * MB,
			eta: 125,
			createdAt: NOW - 2 * MIN,
			startedAt: NOW - 90_000
		}),
		job({
			id: 'jScheduled00001',
			url: 'https://vimeo.com/1084537',
			title: 'Sintel — Third Open Movie by Blender Foundation',
			thumbnail: '/thumbs/vimeo.svg',
			status: 'scheduled',
			startAt: tonight.getTime(),
			quality: '720',
			createdAt: NOW - 30 * MIN
		}),
		job({
			id: 'jHeld0000000001',
			url: 'https://example.org/videos/2024/keynote-recording-full-length-uncut.mp4',
			status: 'held',
			quality: 'best',
			createdAt: NOW - 50 * MIN,
			createdBy: refs.sam
		}),
		job({
			id: 'jFailed00000001',
			url: 'https://www.dailymotion.com/video/x8abcd',
			title: 'Monaco GP highlights',
			status: 'failed',
			error:
				'ERROR: [dailymotion] x8abcd: Unable to download webpage: HTTP Error 403: Forbidden (caused by <HTTPError 403: Forbidden>)',
			createdAt: NOW - 3 * HOUR,
			finishedAt: NOW - 3 * HOUR + 40_000
		}),
		job({
			id: 'jCompleted00001',
			url: 'https://archive.org/details/ElephantsDream',
			title: 'Elephants Dream',
			thumbnail: '/api/files/elephants000001/thumb?v=1',
			folderId: 'fMovies00000001',
			status: 'completed',
			progress: 1,
			fileId: 'elephants000001',
			createdAt: NOW - 8 * DAY,
			startedAt: NOW - 8 * DAY,
			finishedAt: NOW - 8 * DAY + 5 * MIN
		}),
		job({
			id: 'jCancelled00001',
			url: 'https://www.twitch.tv/videos/123456789',
			title: null,
			status: 'cancelled',
			createdAt: NOW - 2 * DAY,
			finishedAt: NOW - 2 * DAY + MIN
		})
	];
}
