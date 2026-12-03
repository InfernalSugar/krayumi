import { expect, test, type Page } from '@playwright/test';
import { canvas, ready, scribble, stubTauri } from './helpers';

// Smart filters: a blur kept on the layer softens it without changing its paint; off,
// the layer is as it was; taken off, gone.

/** pixels that are neither paper nor ink: the soft edges */
const soft = (page: Page) =>
	canvas(page).evaluate((el: HTMLCanvasElement) => {
		const d = el.getContext('2d')!.getImageData(0, 0, el.width, el.height).data;
		let n = 0;
		for (let i = 0; i < d.length; i += 4) if (d[i] > 40 && d[i] < 215) n++;
		return n;
	});

test('a smart blur softens the layer, switches off and comes off', async ({ page }) => {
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
	let before = -1;
	await expect
		.poll(async () => {
			const n = await soft(page);
			const same = n === before;
			before = n;
			return same;
		})
		.toBe(true);
	await page.getByRole('tab', { name: /Layers/ }).click();
	await page.getByText('Layer style').click();
	const smart = page.getByRole('group', { name: 'Smart filters' });
	await smart.getByRole('button', { name: 'Add smart filter' }).click();
	await expect(smart.getByLabel('Smart filter 1')).toHaveValue('gaussian');
	await expect.poll(() => soft(page), { timeout: 10_000 }).toBeGreaterThan(before * 3);
	// off: as it was
	await smart.getByRole('button', { name: 'Gaussian blur' }).click();
	await expect.poll(() => soft(page)).toBe(before);
	// on, then taken off: as it was
	await smart.getByRole('button', { name: 'Gaussian blur' }).click();
	await expect.poll(() => soft(page)).toBeGreaterThan(before * 3);
	await smart.getByRole('button', { name: 'Remove filter 1' }).click();
	await expect.poll(() => soft(page)).toBe(before);
	await expect(smart.getByLabel('Smart filter 1')).toHaveCount(0);
});
