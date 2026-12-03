import { expect, test } from '@playwright/test';
import { ready, stubTauri } from './helpers';

// The Layers panel: a short blend menu that scrolls, and Ctrl+click to pick several layers.

test('the blend menu is short, scrolls, previews and goes back on Escape', async ({ page }) => {
	await stubTauri(page);
	await ready(page);
	await page.getByRole('tab', { name: /Layers/ }).click();
	const blend = page.getByRole('button', { name: 'Blend', exact: true });
	await expect(blend).toHaveText('Normal');
	await blend.click();
	const list = page.getByRole('listbox', { name: 'Blend' });
	await expect(list).toBeVisible();
	const box = (await list.boundingBox())!;
	expect(box.height).toBeLessThanOrEqual(260);
	// longer than it shows: it scrolls
	expect(await list.evaluate((el) => el.scrollHeight > el.clientHeight)).toBe(true);
	await list.hover();
	await page.mouse.wheel(0, 400);
	await expect.poll(() => list.evaluate((el) => el.scrollTop)).toBeGreaterThan(0);
	// arrows preview; Escape goes back
	await page.keyboard.press('ArrowDown');
	await page.keyboard.press('ArrowDown');
	await page.keyboard.press('Escape');
	await expect(list).toBeHidden();
	await expect(blend).toHaveText('Normal');
	// picked: it stays
	await blend.click();
	await list.getByRole('option', { name: 'Multiply', exact: true }).click();
	await expect(blend).toHaveText('Multiply');
	await page.keyboard.press('Control+z');
	await expect(blend).toHaveText('Normal');
});

test('Ctrl+click picks several layers; hide them together', async ({ page }) => {
	await stubTauri(page);
	await ready(page);
	await page.getByRole('tab', { name: /Layers/ }).click();
	const add = page.getByRole('button', { name: 'New layer' });
	await add.click();
	await add.click();
	const rows = page.locator('[data-layer-row]');
	await expect(rows).toHaveCount(3);
	const name = (i: number) => rows.nth(i).locator('button.name');
	await name(0).click();
	await name(2).click({ modifiers: ['ControlOrMeta'] });
	const bar = page.getByRole('group', { name: 'Picked layers' });
	await expect(bar).toContainText('2 layers picked');
	await bar.getByRole('button', { name: 'Hide all' }).click();
	await expect(rows.nth(0).getByRole('button', { name: /^Show / })).toBeVisible();
	await expect(rows.nth(2).getByRole('button', { name: /^Show / })).toBeVisible();
	await expect(rows.nth(1).getByRole('button', { name: /^Hide / })).toBeVisible();
	// Ctrl+click again takes it out; a plain click picks one
	await name(2).click({ modifiers: ['ControlOrMeta'] });
	await expect(bar).toBeHidden();
	await name(1).click();
	await name(2).click({ modifiers: ['Shift'] });
	await expect(page.getByRole('group', { name: 'Picked layers' })).toContainText('2 layers picked');
	await name(0).click();
	await expect(page.getByRole('group', { name: 'Picked layers' })).toBeHidden();
	// a new layer is the current one by itself: the picks end
	await name(1).click({ modifiers: ['ControlOrMeta'] });
	await expect(page.getByRole('group', { name: 'Picked layers' })).toBeVisible();
	await add.click();
	await expect(page.getByRole('group', { name: 'Picked layers' })).toBeHidden();
});
