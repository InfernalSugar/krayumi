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

test('a drag across the canvas sets the filter (drag to blur)', async ({ page }) => {
	await stubTauri(page);
	await ready(page);
	await scribble(page, 0.4);
	await page.getByRole('button', { name: 'Adjust', exact: true }).click();
	await page
		.getByRole('radiogroup', { name: 'Adjustment' })
		.getByRole('radio', { name: 'Filters' })
		.click();
	await page.getByRole('combobox', { name: 'Filter', exact: true }).selectOption('gaussian');
	await expect(page.getByText('Drag across the canvas to change radius')).toBeVisible();
	const radius = page.locator('.filters .slider').first().locator('b');
	await expect(radius).toHaveText('8 px');
	const box = (await canvas(page).boundingBox())!;
	const y = box.y + box.height / 2;
	await page.mouse.move(box.x + 100, y);
	await page.mouse.down();
	await page.mouse.move(box.x + 250, y, { steps: 5 });
	await page.mouse.up();
	// 150 px of a 600 px sweep over 0–100: a quarter of the way up
	await expect(radius).toHaveText('33 px');
});

test('the newer filters are in their groups and run', async ({ page }) => {
	await stubTauri(page);
	await ready(page);
	await scribble(page, 0.4);
	const ink = (p: Page) =>
		canvas(p).evaluate((el: HTMLCanvasElement) => {
			const d = el.getContext('2d')!.getImageData(0, 0, el.width, el.height).data;
			let n = 0;
			for (let i = 0; i < d.length; i += 4) if (d[i] < 128) n++;
			return n;
		});
	await expect.poll(() => ink(page)).toBeGreaterThan(0);
	const before = await ink(page);
	await page.getByRole('button', { name: 'Adjust', exact: true }).click();
	await page
		.getByRole('radiogroup', { name: 'Adjustment' })
		.getByRole('radio', { name: 'Filters' })
		.click();
	const pick = page.getByRole('combobox', { name: 'Filter', exact: true });
	for (const g of ['Blur', 'Sharpen', 'Stylise', 'Distort', 'Colour'])
		await expect(pick.locator(`optgroup[label="${g}"]`)).toBeAttached();
	// invert: the dark line turns light and the paper stays (only paint is inverted)
	await pick.selectOption('invert');
	await expect.poll(() => ink(page), { timeout: 10_000 }).toBe(0);
	// colour to alpha has a colour picker
	await pick.selectOption('colour-alpha');
	await expect(page.getByLabel('Colour to lift out')).toBeVisible();
	await page.getByRole('button', { name: 'Cancel', exact: true }).click();
	await expect.poll(() => ink(page)).toBe(before);
});
