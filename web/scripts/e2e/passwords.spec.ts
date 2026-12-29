/**
 * Passwords of any length (DESIGN §9.3, default server minimum 1): an admin creates a user with
 * "1234" through the UI, that user signs in and changes it to "1"; the short-password hint is
 * shown and never blocks.
 */
import { expect, test } from '@playwright/test';
import { env, login, newE2EContext, onlyInMode } from './helpers';

onlyInMode('private');

const HINT = 'Short passwords are easy to guess.';

test('admin creates a user with 1234; the user signs in and changes it to 1', async ({
	browser
}) => {
	const meta = (await (await fetch(`${env.base}/api/meta`)).json()) as {
		passwordMinLength: number;
	};
	test.skip(meta.passwordMinLength > 4, 'the server requires longer passwords');

	const username = `pw${Date.now().toString(36)}`;
	const admin = await newE2EContext(browser, { width: 1280, height: 800 });
	await login(admin.request, env.adminUser, env.adminPass);
	const ap = await admin.newPage();
	await ap.goto('/admin');
	await ap.getByRole('button', { name: 'New user' }).click();
	const dialog = ap.getByRole('dialog');
	await dialog.getByLabel('Username').fill(username);
	await dialog.getByLabel('Password', { exact: true }).fill('1234');
	await expect(dialog.getByText(HINT)).toBeVisible();
	await dialog.getByRole('button', { name: 'Create user' }).click();
	await expect(dialog).toHaveCount(0);
	await admin.close();

	const ctx = await newE2EContext(browser, { width: 1280, height: 800 });
	const p = await ctx.newPage();
	await p.goto('/login');
	await p.getByLabel('Username').fill(username);
	await p.getByLabel('Password', { exact: true }).fill('1234');
	await p.getByRole('button', { name: 'Sign in' }).click();
	await expect(p).not.toHaveURL(/\/login/);

	await p.goto('/settings');
	await p.getByLabel('Current password', { exact: true }).fill('1234');
	await p.getByLabel('New password', { exact: true }).fill('1');
	await p.getByLabel('Confirm new password', { exact: true }).fill('1');
	await expect(p.getByText(HINT)).toBeVisible();
	await p.getByRole('button', { name: 'Change password' }).click();
	await expect(p.getByText('Password changed.', { exact: false })).toBeVisible();

	// The new one-character password works.
	const check = await newE2EContext(browser, { width: 800, height: 600 });
	await login(check.request, username, '1');
	await check.close();
	await ctx.close();
});
