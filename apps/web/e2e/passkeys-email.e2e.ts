import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test, type Page } from '@playwright/test';
import { E2E_OUTBOX } from '../playwright.config';
import { makeCreator, totp } from './creator';

// Passkeys beside the authenticator app, and changing the account's email (#766).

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

const PASSWORD = 'a good long password';

async function signUp(page: Page, email: string) {
	await page.goto('/signup');
	await page.getByLabel('Email').fill(email);
	await page.getByLabel('Password').fill(PASSWORD);
	await page.getByRole('button', { name: 'Create account' }).click();
	await expect(page).toHaveURL(/\/account/);
}

async function signOutAndIn(page: Page, email: string) {
	await page.goto('/account');
	await page.getByRole('button', { name: 'Sign out' }).click();
	await page.goto('/login');
	await page.getByLabel('Email').fill(email);
	await page.getByLabel('Password').fill(PASSWORD);
	await page.getByRole('button', { name: 'Sign in' }).click();
}

test('add a passkey with a code, sign in with it, change the email, remove it', async ({
	page,
	browserName
}) => {
	test.skip(browserName !== 'chromium', 'the stand-in passkey device is Chromium’s');
	// a stand-in for a phone's or computer's passkey store (Chromium's virtual authenticator)
	const cdp = await page.context().newCDPSession(page);
	await cdp.send('WebAuthn.enable');
	await cdp.send('WebAuthn.addVirtualAuthenticator', {
		options: {
			protocol: 'ctap2',
			transport: 'internal',
			hasResidentKey: true,
			hasUserVerification: true,
			isUserVerified: true,
			automaticPresenceSimulation: true
		}
	});

	const email = `e2e-pk-${Date.now()}-${Math.random()}@example.com`;
	await signUp(page, email);
	makeCreator(email); // (verified, two-step sign-in on: its codes from -1 steps up are unused)
	await page.goto('/account');
	await page.waitForLoadState('networkidle');

	// adding one asks for a code first
	await expect(page.getByRole('heading', { name: 'Passkeys' })).toBeVisible();
	const add = page.locator('form', { has: page.getByRole('button', { name: 'Add a passkey' }) });
	await add.getByLabel('Code to add a passkey').fill('000000');
	await add.getByRole('button', { name: 'Add a passkey' }).click();
	await expect(page.getByRole('alert')).toHaveText('Enter a code from your authenticator app.');
	await add.getByLabel('Code to add a passkey').fill(totp(undefined, -1));
	await add.getByLabel('Name (optional)').fill('Test key');
	await add.getByRole('button', { name: 'Add a passkey' }).click();
	await expect(page.getByText('Passkey added.')).toBeVisible();
	await expect(page.getByText('Test key')).toBeVisible();
	await expect.poll(() => mailTo(email)?.subject).toBe('A passkey was added');

	// signing in: the password, then the passkey instead of a code
	await signOutAndIn(page, email);
	await expect(page).toHaveURL(/\/login\/two-factor/);
	await page.getByRole('button', { name: 'Use a passkey' }).click();
	await expect(page).not.toHaveURL(/\/login/);
	await page.goto('/account');
	await page.waitForLoadState('networkidle');
	await expect(page.getByText(/last used/)).toBeVisible();

	// changing the email: the password and a code, then the link sent to the new one
	const newEmail = `e2e-pk-new-${Date.now()}-${Math.random()}@example.com`;
	const change = page.locator('form', { has: page.getByRole('button', { name: 'Change email' }) });
	await change.getByLabel('New email').fill(newEmail);
	await change.getByLabel('Current password').fill('wrong password!');
	await change.getByLabel('Code from your authenticator app').fill(totp());
	await change.getByRole('button', { name: 'Change email' }).click();
	await expect(page.getByRole('alert')).toHaveText('Your current password is wrong.');
	await change.getByLabel('Current password').fill(PASSWORD);
	await change.getByLabel('Code from your authenticator app').fill(totp());
	await change.getByRole('button', { name: 'Change email' }).click();
	await expect(page.getByText('Sent. Open the link in the new email’s inbox')).toBeVisible();
	await page.reload();
	await expect(
		page.getByText(`Waiting for you to open the link we sent to ${newEmail}`)
	).toBeVisible();
	await expect
		.poll(() => mailTo(email)?.subject)
		.toBe('Someone asked to change your Krayumi email');
	await expect.poll(() => mailTo(newEmail)?.subject).toBe('Confirm your new email for Krayumi');
	const link = /(\/verify-email\?token=[A-Za-z0-9_-]+)/.exec(mailTo(newEmail)!.text)![1];
	await page.goto(link);
	await expect(page.getByRole('status')).toContainText(`your account’s email is now ${newEmail}`);
	await expect.poll(() => mailTo(email)?.subject).toBe('Your Krayumi email changed');

	// the new email signs in (with the passkey again); the old one doesn't
	await signOutAndIn(page, email);
	await expect(page.getByRole('alert')).toContainText('Wrong email or password');
	await page.getByLabel('Email').fill(newEmail);
	await page.getByLabel('Password').fill(PASSWORD);
	await page.getByRole('button', { name: 'Sign in' }).click();
	await expect(page).toHaveURL(/\/login\/two-factor/);
	await page.getByRole('button', { name: 'Use a passkey' }).click();
	await expect(page).not.toHaveURL(/\/login/);

	// removed
	await page.goto('/account');
	await page.waitForLoadState('networkidle');
	await page.getByRole('button', { name: 'Remove' }).click();
	await expect(page.getByText('Passkey removed.')).toBeVisible();
	await expect(page.getByText('Test key')).toHaveCount(0);
});

test('changing the email without two-step sign-in: the password, and not to a taken email', async ({
	page
}) => {
	const email = `e2e-ce-${Date.now()}-${Math.random()}@example.com`;
	const other = `e2e-ce-other-${Date.now()}-${Math.random()}@example.com`;
	await signUp(page, other);
	await page.getByRole('button', { name: 'Sign out' }).click();
	await signUp(page, email);
	await page.waitForLoadState('networkidle');
	const change = page.locator('form', { has: page.getByRole('button', { name: 'Change email' }) });
	await change.getByLabel('New email').fill(other);
	await change.getByLabel('Current password').fill(PASSWORD);
	await change.getByRole('button', { name: 'Change email' }).click();
	await expect(page.getByRole('alert')).toHaveText('That email already has an account.');
	// cancelled before the link is opened: nothing changes
	const next = `e2e-ce-next-${Date.now()}-${Math.random()}@example.com`;
	await change.getByLabel('New email').fill(next);
	await change.getByLabel('Current password').fill(PASSWORD);
	await change.getByRole('button', { name: 'Change email' }).click();
	await expect(page.getByText('Sent. Open the link')).toBeVisible();
	await page.reload();
	await page.waitForLoadState('networkidle');
	await page.getByRole('button', { name: 'Cancel the change' }).click();
	await expect(page.getByText('Cancelled.')).toBeVisible();
	await expect.poll(() => mailTo(next)?.text).toBeTruthy();
	const link = /(\/verify-email\?token=[A-Za-z0-9_-]+)/.exec(mailTo(next)!.text)![1];
	await page.goto(link);
	await expect(page.getByRole('alert')).toContainText('isn’t right or has run out');
});
