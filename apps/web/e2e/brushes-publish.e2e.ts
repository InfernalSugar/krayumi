import Database from 'better-sqlite3';
import { expect, test, type Browser, type Page } from '@playwright/test';
import { E2E_ADMIN, E2E_DB } from '../playwright.config';

// Community brushes from upload to the page (S21-T09): a new account's pack waits for the
// owner, who approves it from blurred previews; reports hide a pack; the owner restores it.

async function signUp(page: Page, email = `e2e-${Date.now()}-${Math.random()}@example.com`) {
	await page.goto('/signup');
	await page.getByLabel('Email').fill(email);
	await page.getByLabel('Password').fill('a good long password');
	await page.getByRole('button', { name: 'Create account' }).click();
	await expect(page).toHaveURL(/\/account/);
	await page.waitForLoadState('networkidle');
	return email;
}

/** The owner: a Google-only account with the listed email (set up here: no Google in e2e). */
async function owner(browser: Browser) {
	const page = await (await browser.newContext()).newPage();
	// (a retry starts the owner afresh)
	const db = new Database(E2E_DB);
	db.prepare('DELETE FROM users WHERE email = ?').run(E2E_ADMIN);
	await signUp(page, E2E_ADMIN);
	db.prepare("UPDATE users SET google_id = 'e2e-google', password_hash = NULL WHERE email = ?").run(
		E2E_ADMIN
	);
	db.close();
	return page;
}

const png4 = Buffer.from(
	'89504e470d0a1a0a0000000d49484452000000040000000408000000008c9ac1a20000001049444154789c633871e2c409065402007d140c81b19e71960000000049454e44ae426082',
	'hex'
);

test('upload → held for review → approved from blurred previews → shown → reported → restored', async ({
	page,
	browser
}) => {
	// a creator with a Donate link
	await signUp(page);
	await page.getByLabel('Display name').fill('Ink Artist');
	await page.getByRole('button', { name: 'Save' }).first().click();
	await expect(page.getByRole('status')).toHaveText('Saved.');
	await page.getByLabel('PayPal link').fill('paypal.me/InkArtist');
	await page.getByRole('button', { name: 'Save' }).nth(1).click();

	// the upload page: the file's checks, then its details
	await page.goto('/brushes/upload');
	await page.waitForLoadState('networkidle');
	await expect(page.getByRole('list', { name: 'Your brush space' })).toContainText('0 of 15 packs');
	await page.getByLabel('Brush file').setInputFiles({
		name: 'Dry tip.png',
		mimeType: 'image/png',
		buffer: png4
	});
	await page.getByRole('button', { name: 'Check my file' }).click();
	await expect(page.getByRole('status')).toContainText('1 brush found');
	await page.getByLabel('Pack name').fill('Dry tips');
	await page.getByLabel(/Description/).fill('A dry little tip.');
	await page.getByLabel(/Tags/).fill('dry, Texture');
	await page.getByLabel('Personal and commercial use').check();
	await page.getByRole('button', { name: 'Share this pack' }).click();
	await expect(page.getByRole('status')).toContainText('A person will look at your pack');

	// not on the brushes page yet
	await page.goto('/brushes');
	await expect(page.getByText('Dry tips')).toHaveCount(0);

	// nobody but the owner sees the review screen
	expect((await page.goto('/admin/brushes'))?.status()).toBe(404);
	const boss = await owner(browser);
	await boss.goto('/admin/brushes');
	const item = boss.getByRole('region', { name: 'Upload Dry tips' });
	await expect(item).toContainText('A new account’s first packs');
	await expect(item.getByRole('img', { name: /Blurred preview/ }).first()).toBeVisible();
	// the previews are small blurred JPEGs made on the server, not the picture itself
	const src = await item.getByRole('img').first().getAttribute('src');
	expect(src).toMatch(/^data:image\/jpeg;base64,/);
	await item.getByRole('button', { name: 'Approve and publish' }).click();
	await expect(boss.getByRole('status')).toHaveText('Published.');

	// shown, with its licence, tip and Donate button
	await page.goto('/brushes');
	await page.getByRole('link', { name: /Dry tips/ }).click();
	await expect(page.getByRole('heading', { name: 'Dry tips' })).toBeVisible();
	await expect(page.getByText('by Ink Artist')).toBeVisible();
	await expect(page.getByText('dry · texture')).toBeVisible();
	await expect(page.getByRole('heading', { name: 'Personal and commercial use' })).toBeVisible();
	const tip = page.getByRole('list', { name: 'Brushes in this pack' }).locator('img');
	await expect(tip).toHaveCount(1);
	// (the tip picture really loads, from the pack's own files)
	await expect.poll(() => tip.evaluate((i: HTMLImageElement) => i.naturalWidth)).toBe(4);
	const donate = page.getByRole('link', { name: 'Donate to Ink Artist' });
	await expect(donate).toHaveAttribute('href', 'https://paypal.me/InkArtist');
	await expect(donate).toHaveAttribute('rel', /noopener/);
	const packUrl = page.url();

	// someone reports it as child abuse: hidden at once
	const other = await (await browser.newContext()).newPage();
	await signUp(other);
	await other.goto(packUrl);
	await other.getByLabel('What’s wrong?').selectOption('csam');
	await other.getByRole('button', { name: 'Report this pack' }).click();
	await expect(other.getByRole('status')).toContainText('your report is in');
	expect((await other.goto(packUrl))?.status()).toBe(404);
	await page.goto(packUrl); // its creator still sees it
	await expect(page.getByText('hidden while it’s reviewed')).toBeVisible();

	// the owner finds nothing wrong: shown again
	await boss.goto('/admin/brushes');
	const reported = boss.getByRole('region', { name: 'Reported Dry tips' });
	await expect(reported).toContainText('1 report (csam) · hidden');
	await reported.getByRole('button', { name: 'Nothing wrong: show it' }).click();
	await expect(boss.getByRole('status')).toHaveText('Restored.');
	expect((await other.goto(packUrl))?.status()).toBe(200);
});
