import { describe, expect, it } from 'vitest';
import {
	checkItemName,
	checkPassword,
	checkUsername,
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
	it('checks passwords', () => {
		expect(checkPassword('short')).not.toBeNull();
		expect(checkPassword('long enough')).toBeNull();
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
	it('allows same-origin paths', () => {
		expect(safeNext('/room/abc?x=1')).toBe('/room/abc?x=1');
	});
	it('rejects open redirects', () => {
		expect(safeNext('https://evil.example')).toBe('/');
		expect(safeNext('//evil.example')).toBe('/');
		expect(safeNext('/\\evil.example')).toBe('/');
		expect(safeNext(null)).toBe('/');
		expect(safeNext('/login?next=/x')).toBe('/');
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
