import { expect, test } from '@playwright/test';
import { ink, ready, scribble, stubTauri } from './helpers';

// Motion keys: moving the layer's Down slider sets a key on this frame and shows the layer
// moved (its paint as drawn); removing the key puts it back.

test('a motion key moves the layer on its frame; removed, it is back', async ({ page }) => {
	await stubTauri(page);
	await ready(page);
	for (let i = 0; i < 4; i++) await page.keyboard.press(']');
	await scribble(page, 0.3);
	await expect.poll(() => ink(page, 0.25, 0.4)).toBeGreaterThan(0);
	await page.getByRole('tab', { name: /Layers/ }).click();
	await page.getByRole('button', { name: 'Motion', exact: true }).click();
	const card = page.getByRole('dialog', { name: 'Motion keys' });
	await expect(card).toBeVisible();
	await card.getByLabel('Down').fill('400');
	await expect(card.getByRole('button', { name: 'Key on frame 1' })).toBeVisible();
	// gone from where it was drawn, lower down now
	await expect.poll(() => ink(page, 0.25, 0.4)).toBe(0);
	await expect.poll(() => ink(page, 0.4, 1)).toBeGreaterThan(0);
	await card.getByRole('button', { name: 'Remove this key' }).click();
	await expect.poll(() => ink(page, 0.25, 0.4)).toBeGreaterThan(0);
	await card.getByRole('button', { name: 'Done' }).click();
	await expect(card).toHaveCount(0);
});
