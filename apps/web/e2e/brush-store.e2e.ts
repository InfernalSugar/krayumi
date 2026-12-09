import { createHash } from 'node:crypto';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test } from '@playwright/test';
import { E2E_BRUSH_STORE } from '../playwright.config';

test('the account page shows community-brush usage against the free limits', async ({ page }) => {
	await page.goto('/signup');
	await page.getByLabel('Email').fill(`e2e-${Date.now()}-${Math.random()}@example.com`);
	await page.getByLabel('Password').fill('a good long password');
	await page.getByRole('button', { name: 'Create account' }).click();
	await expect(page).toHaveURL(/\/account/);
	const usage = page.getByRole('list', { name: 'Community brush usage' });
	await expect(usage).toContainText('0 of 15 packs');
	await expect(usage).toContainText('0.0 MB of 50 MB');
});

test('published files are served by their hash, with fixed types; nothing else is', async ({
	request
}) => {
	const png = Buffer.from('not really a png, but served as one');
	const hash = createHash('sha256').update(png).digest('hex');
	const key = `blobs/${hash.slice(0, 2)}/${hash}.png`;
	mkdirSync(join(E2E_BRUSH_STORE, 'published', 'blobs', hash.slice(0, 2)), { recursive: true });
	writeFileSync(join(E2E_BRUSH_STORE, 'published', key), png);

	const ok = await request.get(`/brush-files/${key}`);
	expect(ok.status()).toBe(200);
	expect(ok.headers()['content-type']).toBe('image/png');
	expect(ok.headers()['cache-control']).toContain('immutable');
	expect(ok.headers()['x-content-type-options']).toBe('nosniff');
	expect(Buffer.from(await ok.body())).toEqual(png);

	for (const bad of [
		`blobs/${hash.slice(0, 2)}/${hash}.html`,
		'blobs/../../etc/passwd',
		'uploads/x'
	])
		expect((await request.get(`/brush-files/${bad}`)).status()).toBe(404);
});
