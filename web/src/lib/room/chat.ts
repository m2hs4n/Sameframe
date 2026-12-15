/** Chat presentation helpers (DESIGN §6.5): grouping, linkifying, media-URL detection. */
import type { ChatMessage, UserRef } from '../api/types';

export const GROUP_WINDOW_MS = 3 * 60_000;

export type ChatGroup =
	| { kind: 'system'; key: string; message: ChatMessage }
	| { kind: 'user'; key: string; user: UserRef; at: number; messages: ChatMessage[] };

/** Consecutive messages by the same author within 3 minutes form one group. */
export function groupChat(messages: ChatMessage[], windowMs = GROUP_WINDOW_MS): ChatGroup[] {
	const out: ChatGroup[] = [];
	for (const m of messages) {
		if (m.kind === 'system' || !m.user) {
			out.push({ kind: 'system', key: m.id, message: m });
			continue;
		}
		const last = out.at(-1);
		if (
			last?.kind === 'user' &&
			last.user.id === m.user.id &&
			m.at - last.messages[last.messages.length - 1].at <= windowMs
		) {
			last.messages.push(m);
		} else {
			out.push({ kind: 'user', key: m.id, user: m.user, at: m.at, messages: [m] });
		}
	}
	return out;
}

export type ChatToken =
	{ type: 'text'; text: string } | { type: 'link'; href: string; text: string };

const URL_RE = /\bhttps?:\/\/[^\s<>"']+/gi;
const TRAILING = /[.,;:!?)\]}'"]+$/;

/** Splits text into plain runs and http(s) links. Never produces HTML. */
export function linkify(text: string): ChatToken[] {
	const out: ChatToken[] = [];
	let last = 0;
	for (const m of text.matchAll(URL_RE)) {
		let url = m[0];
		// Keep trailing punctuation out of the link ("see https://x.com/a.")…
		const trail = TRAILING.exec(url)?.[0] ?? '';
		// …but keep a closing paren that has an opening one in the URL (Wikipedia style).
		let cut = trail.length;
		if (trail.startsWith(')') && url.includes('(')) cut = trail.length - 1;
		if (cut > 0) url = url.slice(0, url.length - cut);
		const start = m.index;
		if (start > last) out.push({ type: 'text', text: text.slice(last, start) });
		out.push({ type: 'link', href: url, text: url });
		last = start + url.length;
	}
	if (last < text.length) out.push({ type: 'text', text: text.slice(last) });
	return out;
}

const MEDIA_EXT = /\.(mp4|m4v|webm|mov|ogv|mkv|m3u8|mp3|m4a|aac|ogg|oga|opus|flac|wav|weba)$/i;

/** Looks like something the room can play (YouTube or a media file / stream link). */
export function isMediaUrl(href: string): boolean {
	try {
		const u = new URL(href);
		if (u.protocol !== 'http:' && u.protocol !== 'https:') return false;
		const host = u.hostname.replace(/^(www\.|m\.|music\.)/, '');
		if (host === 'youtu.be' || host === 'youtube.com') return true;
		return MEDIA_EXT.test(u.pathname);
	} catch {
		return false;
	}
}

/** A single http(s) URL (what the add-bar resolves). */
export function asUrl(text: string): string | null {
	const t = text.trim();
	if (!/^https?:\/\/\S+$/i.test(t)) return null;
	try {
		return new URL(t).href === '' ? null : t;
	} catch {
		return null;
	}
}
