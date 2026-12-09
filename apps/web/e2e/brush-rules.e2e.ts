import { expect, test } from '@playwright/test';

test('community brush rules: ownership, the three licences, banned list, strikes', async ({
	page
}) => {
	await page.goto('/community/rules');
	await expect(page.getByRole('heading', { name: 'Community brush rules' })).toBeVisible();
	await expect(page.getByText('You own 100% of the brushes you upload.')).toBeVisible();
	for (const name of ['Personal use', 'Personal and commercial use', 'Free for anything (CC0)'])
		await expect(page.getByRole('region', { name })).toBeVisible();
	await expect(page.getByText('Brushes made by AI.')).toBeVisible();
	await expect(page.getByText('4 strikes:')).toBeVisible();
	await page.getByRole('link', { name: /Send a takedown request/ }).click();
	await expect(page).toHaveURL(/\/community\/takedown$/);
});

test('a takedown request is refused until complete, then stored', async ({ page }) => {
	await page.goto('/community/takedown');
	await page.getByLabel('Your full name', { exact: true }).fill('Ann Artist');
	await page.getByLabel('Email').fill('ann@example.com');
	await page.getByLabel('the owner of the work').check();
	await page.getByLabel(/Which brush or pack/).fill('Soft charcoal pack');
	await page.getByLabel(/Where is your original/).fill('https://shop.example/charcoal');
	await page.getByLabel(/in good faith/).check();
	await page.getByLabel(/is accurate/).check();
	await page.getByLabel(/Signature/).fill('Someone Else');
	await page.getByRole('button', { name: 'Send request' }).click();
	await expect(page.getByRole('alert')).toContainText('signature');
	// what was typed survives the refusal
	await expect(page.getByLabel(/Which brush or pack/)).toHaveValue('Soft charcoal pack');

	await page.getByLabel(/Signature/).fill('Ann Artist');
	await page.getByLabel(/in good faith/).check();
	await page.getByLabel(/is accurate/).check();
	await page.getByRole('button', { name: 'Send request' }).click();
	await expect(page.getByRole('status')).toContainText('your request is in');
});
