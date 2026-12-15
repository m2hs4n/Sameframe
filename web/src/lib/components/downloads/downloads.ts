/**
 * Pure helpers for the downloads page (DESIGN §5.5): status pills, per-state actions,
 * progress line, URL checks and the "Later…" time picker.
 */
import type { DownloadJob, DownloadQuality, DownloadStatus } from '../../api/types';
import type { BadgeTone } from '../../ui';
import { formatEta, formatPercent, formatSpeed } from '../../format';

export const STATUS: Record<
	DownloadStatus,
	{ label: string; tone: BadgeTone; shimmer?: boolean; pulse?: boolean }
> = {
	held: { label: 'On hold', tone: 'neutral' },
	scheduled: { label: 'Scheduled', tone: 'info' },
	queued: { label: 'Queued', tone: 'neutral' },
	probing: { label: 'Checking link', tone: 'accent', pulse: true },
	downloading: { label: 'Downloading', tone: 'accent', pulse: true },
	processing: { label: 'Processing', tone: 'accent', shimmer: true },
	completed: { label: 'Completed', tone: 'ok' },
	failed: { label: 'Failed', tone: 'danger' },
	cancelled: { label: 'Cancelled', tone: 'neutral' }
};

/** States with work going on (a progress bar is shown). */
export const ACTIVE: DownloadStatus[] = ['queued', 'probing', 'downloading', 'processing'];

export type JobAction = 'start' | 'cancel' | 'retry' | 'open' | 'watch' | 'remove';

/**
 * Actions by state (DESIGN §5.5, matching what the server accepts):
 * start: held / scheduled · cancel: scheduled / queued / probing / downloading ·
 * retry: failed / cancelled · open + watch: completed (with a file) ·
 * remove: held / scheduled / completed / failed / cancelled.
 */
export function jobActions(job: Pick<DownloadJob, 'status' | 'fileId'>): JobAction[] {
	switch (job.status) {
		case 'held':
			return ['start', 'remove'];
		case 'scheduled':
			return ['start', 'cancel', 'remove'];
		case 'queued':
		case 'probing':
		case 'downloading':
			return ['cancel'];
		case 'processing':
			return [];
		case 'completed':
			return job.fileId ? ['open', 'watch', 'remove'] : ['remove'];
		case 'failed':
		case 'cancelled':
			return ['retry', 'remove'];
	}
}

/** `42% · 3.1 MB/s · 2 min left` (parts that are unknown are left out). */
export function progressLine(job: Pick<DownloadJob, 'status' | 'progress' | 'speed' | 'eta'>) {
	if (job.status === 'queued') return 'Waiting for a free slot…';
	if (job.status === 'probing') return 'Checking the link…';
	if (job.status === 'processing') return 'Preparing the file for playback…';
	const parts = [formatPercent(job.progress)];
	if (job.speed != null && job.speed > 0) parts.push(formatSpeed(job.speed));
	const eta = formatEta(job.eta);
	if (eta) parts.push(eta);
	return parts.join(' · ');
}

/** Newest first. */
export function sortJobs(jobs: DownloadJob[]): DownloadJob[] {
	return [...jobs].sort((a, b) => b.createdAt - a.createdAt);
}

export function upsertJob(jobs: DownloadJob[], job: DownloadJob): DownloadJob[] {
	const i = jobs.findIndex((j) => j.id === job.id);
	if (i === -1) return sortJobs([job, ...jobs]);
	const next = [...jobs];
	next[i] = job;
	return next;
}

/** Null when fine, else what's wrong with the link. */
export function checkUrl(v: string): string | null {
	const t = v.trim();
	if (!t) return 'Paste a link to a video.';
	let u: URL;
	try {
		u = new URL(t);
	} catch {
		return 'Enter a link starting with http:// or https://.';
	}
	if (u.protocol !== 'http:' && u.protocol !== 'https:') {
		return 'Only http:// and https:// links can be downloaded.';
	}
	return null;
}

export const QUALITIES: { value: DownloadQuality; label: string }[] = [
	{ value: 'best', label: 'Best available' },
	{ value: '2160', label: '2160p (4K)' },
	{ value: '1440', label: '1440p' },
	{ value: '1080', label: '1080p' },
	{ value: '720', label: '720p' },
	{ value: '480', label: '480p' }
];

export function qualityLabel(q: DownloadQuality): string {
	return q === 'best' ? 'Best quality' : `${q}p`;
}

/** `YYYY-MM-DDTHH:mm` in local time, for `<input type="datetime-local">`. */
export function toLocalInput(ts: number): string {
	const d = new Date(ts);
	const p = (n: number) => String(n).padStart(2, '0');
	return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}T${p(d.getHours())}:${p(d.getMinutes())}`;
}

/** Epoch ms from a `datetime-local` value (local time), or null when empty/invalid. */
export function fromLocalInput(v: string): number | null {
	const m = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})/.exec(v);
	if (!m) return null;
	const [, y, mo, d, h, mi] = m.map(Number);
	const ts = new Date(y, mo - 1, d, h, mi).getTime();
	return Number.isFinite(ts) ? ts : null;
}

/** A sensible default for "Later…": the next half hour at least 30 minutes away. */
export function defaultLater(now = Date.now()): number {
	const half = 30 * 60_000;
	return Math.ceil((now + half) / half) * half;
}
