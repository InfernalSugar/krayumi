import { expect, test, type Page } from '@playwright/test';
import { canvas, ready, scribble, stubTauri } from './helpers';

// Filters: a Gaussian blur softens a line (many in-between greys where there were few),
// shows before Apply, and undoes in one step.

/** pixels that are neither paper nor ink: the soft edges */
const soft = (page: Page) =>
	canvas(page).evaluate((el: HTMLCanvasElement) => {
		const d = el.getContext('2d')!.getImageData(0, 0, el.width, el.height).data;
		let n = 0;
		for (let i = 0; i < d.length; i += 4) if (d[i] > 40 && d[i] < 215) n++;
		return n;
	});

test('Gaussian blur softens the layer, and undoes in one step', async ({ page }) => {
	await stubTauri(page);
	await ready(page);
	await page.getByRole('tab', { name: /^Brushes/ }).click();
	await page.getByLabel('Brush category').selectOption({ label: 'Inks & pens' });
	await page
		.getByRole('list', { name: 'Brushes' })
		.getByRole('button', { name: 'Inker 1', exact: true })
		.click();
	for (let i = 0; i < 4; i++) await page.keyboard.press(']');
	await scribble(page, 0.4);
	await expect.poll(() => soft(page)).toBeGreaterThan(0);
	const before = await soft(page);

	await page.getByRole('button', { name: 'Adjust', exact: true }).click();
	await page
		.getByRole('radiogroup', { name: 'Adjustment' })
		.getByRole('radio', { name: 'Filters' })
		.click();
	const pick = page.getByRole('combobox', { name: 'Filter', exact: true });
	await expect(pick.getByRole('option', { name: 'Gaussian blur' })).toBeAttached();
	await pick.selectOption('gaussian');
	// previewed before Apply
	await expect.poll(() => soft(page), { timeout: 10_000 }).toBeGreaterThan(before * 3);
	await page.getByRole('button', { name: 'Apply', exact: true }).click();
	const blurred = await soft(page);
	expect(blurred).toBeGreaterThan(before * 3);

	await page.getByRole('button', { name: 'Undo' }).click();
	await expect.poll(() => soft(page)).toBe(before);
});
