import { describe, expect, it } from 'vitest';
import type { Folder, LibraryFile, User } from '../../api/types';
import {
	baseNameRange,
	buildTree,
	canManageFile,
	canManageFolder,
	descendantIds,
	folderLabel,
	folderPath,
	sortFiles,
	sortFolders,
	typeLabel
} from './library';

const folder = (id: string, parentId: string | null, name = id, by = 'u1'): Folder => ({
	id,
	parentId,
	name,
	createdBy: { id: by, name: by, avatarColor: '#000000' },
	createdAt: 0
});

const file = (over: Partial<LibraryFile>): LibraryFile => ({
	id: 'f',
	folderId: null,
	subtitles: [],
	name: 'a.mp4',
	size: 1,
	mime: 'video/mp4',
	kind: 'video',
	duration: null,
	width: null,
	height: null,
	videoCodec: null,
	audioCodec: null,
	container: null,
	compat: 'ok',
	status: 'ready',
	error: null,
	thumbnail: null,
	owner: { id: 'u1', name: 'A', avatarColor: '#000000' },
	source: 'upload',
	sourceUrl: null,
	createdAt: 0,
	...over
});

const user = (over: Partial<User>): User => ({
	id: 'u1',
	username: 'a',
	displayName: 'A',
	avatarColor: '#000000',
	role: 'user',
	canCreateRooms: false,
	canUpload: true,
	canDownload: false,
	canManageLibrary: false,
	disabled: false,
	createdAt: 0,
	lastSeenAt: null,
	email: null,
	guest: false,
	...over
});

describe('rights', () => {
	it('lets owners, library managers and admins manage', () => {
		const f = file({});
		expect(canManageFile(user({}), f)).toBe(true);
		expect(canManageFile(user({ id: 'u2' }), f)).toBe(false);
		expect(canManageFile(user({ id: 'u2', canManageLibrary: true }), f)).toBe(true);
		expect(canManageFile(user({ id: 'u2', role: 'admin' }), f)).toBe(true);
		expect(canManageFile(null, f)).toBe(false);
		expect(canManageFolder(user({ id: 'u2' }), folder('a', null))).toBe(false);
		expect(canManageFolder(user({}), folder('a', null))).toBe(true);
	});
});

describe('sorting', () => {
	const files = [
		file({ id: '1', name: 'Episode 10.mkv', size: 5, createdAt: 3 }),
		file({ id: '2', name: 'episode 2.mkv', size: 9, createdAt: 1 }),
		file({ id: '3', name: 'Alpha.mp4', size: 5, createdAt: 2 })
	];
	it('sorts names naturally and case-insensitively', () => {
		expect(sortFiles(files, { key: 'name', dir: 'asc' }).map((f) => f.id)).toEqual(['3', '2', '1']);
	});
	it('sorts by size with name as tie-breaker, and by date', () => {
		expect(sortFiles(files, { key: 'size', dir: 'desc' }).map((f) => f.id)).toEqual([
			'2',
			'1',
			'3'
		]);
		expect(sortFiles(files, { key: 'date', dir: 'asc' }).map((f) => f.id)).toEqual(['2', '3', '1']);
	});
	it('sorts folders by name for size', () => {
		const fs = [folder('b', null, 'B'), folder('a', null, 'a')];
		expect(sortFolders(fs, { key: 'size', dir: 'asc' }).map((f) => f.id)).toEqual(['a', 'b']);
	});
});

describe('folder tree', () => {
	const fs = [
		folder('m', null, 'Movies'),
		folder('m24', 'm', '2024'),
		folder('m24x', 'm24', 'Extras'),
		folder('a', null, 'Anime'),
		folder('orphan', 'gone', 'Lost')
	];
	it('builds a sorted tree and keeps orphans at the root', () => {
		const tree = buildTree(fs);
		expect(tree.map((n) => n.folder.name)).toEqual(['Anime', 'Lost', 'Movies']);
		expect(tree[2].children[0].children[0].folder.id).toBe('m24x');
		expect(tree[2].children[0].children[0].depth).toBe(2);
	});
	it('finds descendants (a folder cannot move into them)', () => {
		expect([...descendantIds(fs, ['m'])].sort()).toEqual(['m', 'm24', 'm24x']);
	});
	it('labels paths', () => {
		expect(folderPath(fs, 'm24x').map((f) => f.name)).toEqual(['Movies', '2024', 'Extras']);
		expect(folderLabel(fs, 'm24')).toBe('Library / Movies / 2024');
		expect(folderLabel(fs, null)).toBe('Library');
	});
	it('survives cycles', () => {
		const cyc = [folder('x', 'y'), folder('y', 'x')];
		expect(folderPath(cyc, 'x').length).toBe(2);
	});
});

describe('labels', () => {
	it('derives type and base name', () => {
		expect(typeLabel(file({ name: 'Movie.final.mkv' }))).toBe('MKV');
		expect(typeLabel(file({ name: 'noext', container: 'mov,mp4,m4a' }))).toBe('MOV');
		expect(baseNameRange('Movie.final.mkv')).toEqual([0, 11]);
		expect(baseNameRange('.hidden')).toEqual([0, 7]);
	});
});
