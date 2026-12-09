import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test } from '@playwright/test';
import { E2E_OUTBOX } from '../playwright.config';
import { totp } from './creator';

// Email verification and two-step sign-in, as a person meets them (S21-T15).

function mailTo(email: string): { subject: string; text: string } | undefined {
	let files: string[];
	try {
		files = readdirSync(E2E_OUTBOX).sort();
	} catch {
		return undefined;
	}
	return files
		.map((f) => JSON.parse(readFileSync(join(E2E_OUTBOX, f), 'utf8')))
		.filter((m) => m.to === email)
		.pop();
}

test('confirm the email, turn on two-step sign-in, then sign in with a code and a recovery code', async ({
	page
}) => {
	const email = `e2e-${Date.now()}-${Math.random()}@example.com`;
	await page.goto('/signup');
	await page.getByLabel('Email').fill(email);
	await page.getByLabel('Password').fill('a good long password');
	await page.getByRole('button', { name: 'Create account' }).click();
	await expect(page).toHaveURL(/\/account/);
	await expect(page.getByRole('heading', { name: 'Confirm your email' })).toBeVisible();

	// sharing brushes waits for both
	await page.goto('/brushes/upload');
	await expect(page.getByText('Confirm your email')).toBeVisible();
	await expect(page.getByText('Turn on two-step sign-in')).toBeVisible();

	// the link in the email
	await expect.poll(() => mailTo(email)?.subject).toBe('Confirm your email for Krayumi');
	const link = /(\/verify-email\?token=[A-Za-z0-9_-]+)/.exec(mailTo(email)!.text)![1];
	await page.goto(link);
	await expect(page.getByRole('status')).toHaveText('Thanks: your email is confirmed.');
	await page.goto(link); // used once
	await expect(page.getByRole('alert')).toContainText('isn’t right or has run out');

	// two-step sign-in, from the account page
	await page.goto('/account');
	await page.waitForLoadState('networkidle');
	await expect(page.getByRole('heading', { name: 'Confirm your email' })).toHaveCount(0);
	await page.getByRole('button', { name: 'Set up two-step sign-in' }).click();
	await expect(page.getByRole('img', { name: 'QR code for your authenticator app' })).toBeVisible();
	const key = (await page.getByText('Can’t scan? Type this key:').locator('code').textContent())!;
	await page.getByLabel('Code from the app').fill('000000');
	await page.getByRole('button', { name: 'Turn on' }).click();
	await expect(page.getByRole('alert')).toContainText('isn’t right');
	await page.getByLabel('Code from the app').fill(totp(key));
	await page.getByRole('button', { name: 'Turn on' }).click();
	const codes = page.getByRole('list', { name: 'Recovery codes' });
	await expect(codes.getByRole('listitem')).toHaveCount(10);
	const recovery = (await codes.getByRole('listitem').first().textContent())!.trim();
	await expect.poll(() => mailTo(email)?.subject).toBe('Two-step sign-in is on');

	// now sharing is open
	await page.goto('/brushes/upload');
	await expect(page.getByLabel('Brush file')).toBeVisible();

	const signOutAndIn = async () => {
		await page.goto('/account');
		await page.getByRole('button', { name: 'Sign out' }).click();
		await page.goto('/login');
		await page.getByLabel('Email').fill(email);
		await page.getByLabel('Password').fill('a good long password');
		await page.getByRole('button', { name: 'Sign in' }).click();
		await expect(page).toHaveURL(/\/login\/two-factor/);
	};
	// a code from the app (the next one: each code works once)
	await signOutAndIn();
	await page.getByLabel('Code').fill('123456');
	await page.getByRole('button', { name: 'Sign in' }).click();
	await expect(page.getByRole('alert')).toContainText('isn’t right');
	await page.getByLabel('Code').fill(totp(key, 1));
	await page.getByRole('button', { name: 'Sign in' }).click();
	await expect(page).not.toHaveURL(/\/login/);
	// a recovery code, once
	await signOutAndIn();
	await page.getByLabel('Code').fill(recovery);
	await page.getByRole('button', { name: 'Sign in' }).click();
	await expect(page).not.toHaveURL(/\/login/);
	await page.goto('/account');
	await expect(page.getByText('Recovery codes left: 9')).toBeVisible();
});
