/** Built-in landing copy (PRODUCTION §12.1); the operator may replace the hero texts in Admin → Site. */
import type { SiteInfo } from '../../api/types';

export const HERO_TITLE = 'Watch together. Same frame, every screen.';
export const HERO_TEXT =
	'Make a room, put on a film, a YouTube video or a link, and send the link to your friends. ' +
	'Everyone sees the same moment on their own screen, with chat and calls on the side.';

export const STEPS = [
	{ title: 'Make a room', text: 'One click. Give it a name your friends will recognise.' },
	{
		title: 'Add a film or a link',
		text: 'Paste a YouTube or video link, or upload a file from your computer.'
	},
	{
		title: 'Share the link',
		text: 'Friends open it and watch with you. Play, pause or skip, and it happens for everyone.'
	}
] as const;

export type Faq = { q: string; a: string };

/** The four questions; the payment answer follows what this site accepts. */
export function faqs(info: Pick<SiteInfo, 'payments'>): Faq[] {
	const pay: string[] = [];
	if (info.payments.stripe)
		pay.push('Pay by card at checkout; the plan starts as soon as the payment arrives.');
	if (info.payments.manual)
		pay.push(
			info.payments.stripe
				? 'You can also pay another way: you get instructions, and the plan starts once the payment is confirmed.'
				: 'Choose a plan and you get payment instructions; the plan starts once the payment is confirmed.'
		);
	pay.push(
		'Each purchase covers one period and nothing renews by itself. Have a code? Redeem it on the Plans page.'
	);
	return [
		{
			q: 'Do my friends need an account?',
			a: 'Not with a public link: they open it, type a name and they’re in. Otherwise they create a free account and join with your room link.'
		},
		{
			q: 'What can I play?',
			a: 'YouTube videos, links to video files and streams, and films you upload to your own library when your plan includes storage.'
		},
		{
			q: 'Where are my files?',
			a: 'On this server, in a library only you can see. People in your room can watch what you play, nothing else.'
		},
		{ q: 'How do I pay?', a: pay.join(' ') }
	];
}

/** The footer contact as a link when it is exactly an e-mail address or a web address. */
export function contactHref(contact: string): string | null {
	const c = contact.trim();
	if (/^[^\s@<>]+@[^\s@<>]+\.[^\s@<>]+$/.test(c)) return `mailto:${c}`;
	if (/^https?:\/\/[^\s<>]+$/i.test(c)) return c;
	return null;
}
