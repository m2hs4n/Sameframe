import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Media, Subtitle } from '../api/types';
import { cueText } from './cues';
import { SubtitleController } from './controller.svelte';
import { SubtitlePrefs, type Store } from './prefs';

class MapStore implements Store {
	map = new Map<string, string>();
	getItem(k: string) {
		return this.map.get(k) ?? null;
	}
	setItem(k: string, v: string) {
		this.map.set(k, v);
	}
	removeItem(k: string) {
		this.map.delete(k);
	}
}

const track = (id: string, language: string | null): Subtitle => ({
	id,
	fileId: 'f1',
	label: id,
	language,
	origin: 'upload',
	url: `/api/subtitles/${id}.vtt?v=1`,
	createdAt: 0
});

const film = (id: string, subtitles: Subtitle[], ref = 'f1'): Media => ({
	id,
	source: 'file',
	kind: 'video',
	url: `/api/files/${ref}/stream`,
	ref,
	title: 'Film',
	thumbnail: null,
	duration: 60,
	addedBy: { id: 'u1', name: 'Sam', avatarColor: '#000000' },
	addedAt: 0,
	subtitles
});

const VTT = 'WEBVTT\n\n00:01.000 --> 00:02.000\nHello\n';

describe('SubtitleController', () => {
	beforeEach(() => {
		vi.stubGlobal(
			'fetch',
			vi.fn(() => Promise.resolve(new Response(VTT, { status: 200 })))
		);
	});
	afterEach(() => vi.unstubAllGlobals());

	const flush = () => new Promise((r) => setTimeout(r, 0));

	it('selects per film, then by preferred language, and falls back to off on removal', async () => {
		const store = new MapStore();
		const subs = new SubtitleController(new SubtitlePrefs(store));
		const en = track('en1', 'en');
		const fa = track('fa1', 'fa');
		subs.setMedia(film('m1', [en, fa]));
		expect(subs.active).toBeNull();

		subs.select(fa);
		await flush();
		expect(subs.index && cueText(subs.index.at(1.5)[0])).toBe('Hello');
		expect(store.getItem('sameframe.subs.file.f1')).toBe('fa1');

		// Another film with a Persian track: the preferred language picks it silently.
		const fa2 = { ...track('fa2', 'fa-IR'), fileId: 'f2' };
		subs.setMedia(film('m2', [fa2], 'f2'));
		expect(subs.active).toMatchObject({ kind: 'track', track: { id: 'fa2' } });

		// Back to the first film: its own choice wins; a broadcast removing it → off.
		subs.setMedia(film('m3', [en, fa]));
		expect(subs.active).toMatchObject({ track: { id: 'fa1' } });
		subs.setMedia(film('m3', [en]));
		expect(subs.active).toBeNull();
		expect(subs.tracks).toEqual([en]);
		// `c` brings back something: the remembered one is gone, so the first track.
		expect(subs.toggle()).toBe(true);
		expect(subs.active).toMatchObject({ track: { id: 'en1' } });
		expect(subs.toggle()).toBe(true);
		expect(subs.active).toBeNull();
		expect(store.getItem('sameframe.subs.lang')).toBe('off');
	});

	it('opens a local SRT, decodes it and re-decodes with another encoding', async () => {
		const subs = new SubtitleController(new SubtitlePrefs(new MapStore()));
		subs.setMedia({ ...film('m1', []), source: 'direct', ref: null, url: 'https://x/a.mp4' });
		// "سلام" in Windows-1256, no language hints → Windows-1252 first.
		const bytes = new Uint8Array([
			...new TextEncoder().encode('1\n00:00:01,000 --> 00:00:02,000\n'),
			0xd3,
			0xe1,
			0xc7,
			0xe3,
			0x0a
		]);
		const file = new File([bytes], 'film.srt');
		await subs.openLocal(file);
		expect(subs.active?.kind).toBe('local');
		subs.setLocalEncoding('windows-1256');
		expect(cueText(subs.index!.at(1.5)[0])).toBe('سلام');
		expect(subs.toggle()).toBe(true);
		expect(subs.active).toBeNull();
		expect(subs.toggle()).toBe(true);
		expect(subs.active?.kind).toBe('local');
		expect(cueText(subs.index!.at(1.5)[0])).toBe('سلام');
		await expect(subs.openLocal(new File(['x'], 'a.ass'))).rejects.toThrow();
	});
});
