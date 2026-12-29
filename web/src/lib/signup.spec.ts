import { describe, expect, it } from 'vitest';
import { ApiError } from './api/client';
import { checkEmail, signupErrorPlace } from './signup';
import { navItems } from './components/shell/nav';

describe('sign-up', () => {
	it('checks the e-mail address', () => {
		expect(checkEmail('')).toMatch(/Enter/);
		expect(checkEmail('nope')).toMatch(/doesn’t look/);
		expect(checkEmail(' ava@example.com ')).toBeNull();
	});
	it('puts server errors where they belong', () => {
		expect(signupErrorPlace(new ApiError(409, 'conflict', 'That username is taken.'))).toBe(
			'username'
		);
		expect(signupErrorPlace(new ApiError(409, 'conflict', 'That e-mail address is in use.'))).toBe(
			'email'
		);
		expect(signupErrorPlace(new ApiError(403, 'signup_closed', 'Closed'))).toBe('closed');
		// `error.field` wins over the wording
		expect(signupErrorPlace(new ApiError(409, 'conflict', 'Already in use.', null, 'email'))).toBe(
			'email'
		);
		expect(
			signupErrorPlace(new ApiError(409, 'conflict', 'That e-mail is taken', null, 'username'))
		).toBe('username');
		expect(signupErrorPlace(new ApiError(429, 'rate_limited', 'Later'))).toBe('form');
	});
});

describe('navigation', () => {
	const labels = (can: boolean, production: boolean) =>
		navItems(() => can, production).map((i) => i.label);
	it('shows Plans in production mode only', () => {
		expect(labels(false, true)).toEqual(['Rooms', 'Library', 'Plans']);
		expect(labels(false, false)).toEqual(['Rooms', 'Library']);
		expect(labels(true, true)).toEqual(['Rooms', 'Library', 'Downloads', 'Plans', 'Admin']);
	});
});
