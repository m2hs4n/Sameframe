import { describe, expect, it } from 'vitest';
import {
	checkItemName,
	checkPassword,
	checkUsername,
	passwordHint,
	SHORT_PASSWORD_HINT,
	generatePassword,
	parseRoomInput,
	safeNext
} from './validate';

describe('validation', () => {
	it('checks usernames', () => {
		expect(checkUsername('ab')).not.toBeNull();
		expect(checkUsername('sam.k-1_x')).toBeNull();
		expect(checkUsername('no spaces')).not.toBeNull();
	});
	it('checks passwords against the default minimum of 1', () => {
		expect(checkPassword('')).toBe('Enter a password.');
		expect(checkPassword('1')).toBeNull();
		expect(checkPassword('1234')).toBeNull();
		expect(checkPassword('x'.repeat(201))).not.toBeNull();
		// No minimum message at all; a neutral hint below 8 characters, none from 8 on.
		expect(passwordHint('')).toBeNull();
		expect(passwordHint('1234')).toBe(SHORT_PASSWORD_HINT);
		expect(passwordHint('12345678')).toBeNull();
	});
	it('checks passwords against a minimum of 8', () => {
		expect(checkPassword('1234567', 8)).toBe('At least 8 characters.');
		expect(checkPassword('12345678', 8)).toBeNull();
		expect(passwordHint('', 8)).toBe('At least 8 characters.');
		expect(passwordHint('12345678', 8)).toBe('At least 8 characters.');
	});
	it('checks passwords against a minimum of 12', () => {
		expect(checkPassword('long enough', 12)).toBe('At least 12 characters.');
		expect(checkPassword('long enough!', 12)).toBeNull();
		expect(passwordHint('abc', 12)).toBe('At least 12 characters.');
		expect(passwordHint('long enough!', 12)).toBe('At least 12 characters.');
	});
	it('checks item names', () => {
		expect(checkItemName('Holiday.mp4')).toBeNull();
		expect(checkItemName('a/b')).not.toBeNull();
		expect(checkItemName('')).not.toBeNull();
	});
	it('generates passwords', () => {
		const p = generatePassword(20);
		expect(p).toHaveLength(20);
		expect(checkPassword(p)).toBeNull();
	});
});

describe('safeNext', () => {
	const origin = 'https://watch.example.com';
	const next = (v: string | null | undefined) => safeNext(v, '/', origin);
	/** What `url.searchParams.get('next')` yields for a raw query string value. */
	const fromQuery = (raw: string) => new URLSearchParams(`next=${raw}`).get('next');

	it('allows same-origin paths', () => {
		expect(next('/room/abc?x=1')).toBe('/room/abc?x=1');
		expect(next('/library#top')).toBe('/library#top');
		expect(next('/')).toBe('/');
		expect(next(fromQuery('%2Froom%2Fabc%3Ftab%3Dchat'))).toBe('/room/abc?tab=chat');
	});
	it('rejects protocol-relative and backslash tricks', () => {
		expect(next('//evil.example')).toBe('/');
		expect(next('/\\evil.example')).toBe('/');
		expect(next('/\\/evil.example')).toBe('/');
		expect(next(fromQuery('%2F%5Cevil.example'))).toBe('/');
	});
	it('rejects tab / newline variants (the URL parser strips them)', () => {
		expect(next('/\t/evil.example')).toBe('/');
		expect(next('/\n/evil.example')).toBe('/');
		expect(next('/\r\n/evil.example')).toBe('/');
		expect(next(fromQuery('/%09/evil.example'))).toBe('/');
		expect(next(fromQuery('/%0A/evil.example'))).toBe('/');
		expect(next(fromQuery('/%0D%0A/evil.example'))).toBe('/');
		// Still encoded (double-encoded in the link): harmless, stays a local path.
		expect(next('/%0A/evil.example')).toBe('/%0A/evil.example');
	});
	it('rejects absolute URLs and other schemes', () => {
		expect(next('https://evil.example')).toBe('/');
		expect(next('https://watch.example.com/room/x')).toBe('/');
		expect(next('javascript:alert(1)')).toBe('/');
		expect(next(fromQuery('javascript%3Aalert(1)'))).toBe('/');
		expect(next('data:text/html,x')).toBe('/');
	});
	it('falls back when empty or pointing at sign-in', () => {
		expect(next('')).toBe('/');
		expect(next(null)).toBe('/');
		expect(next(undefined)).toBe('/');
		expect(next('/login?next=/x')).toBe('/');
		expect(next('/invite/abc')).toBe('/');
		expect(safeNext('//evil.example', '/rooms', origin)).toBe('/rooms');
	});
});

describe('parseRoomInput', () => {
	it('accepts links, paths and codes', () => {
		expect(parseRoomInput('https://watch.example.com/room/Ab3_x-9Kq2')).toBe('Ab3_x-9Kq2');
		expect(parseRoomInput('http://localhost:5173/room/abc123?tab=chat')).toBe('abc123');
		expect(parseRoomInput('/room/abc123')).toBe('abc123');
		expect(parseRoomInput('  abc123  ')).toBe('abc123');
	});
	it('rejects junk', () => {
		expect(parseRoomInput('')).toBeNull();
		expect(parseRoomInput('hello world')).toBeNull();
		expect(parseRoomInput('https://youtube.com/watch?v=x')).toBeNull();
	});
});
