import { expect, test, type Page } from '@playwright/test';
import { canvas, ready, scribble, stubTauri } from './helpers';

// Actions: an Invert applied while recording is kept as an action; played back, it does
// the same again (after undoing it).

const dark = (page: Page) =>
	canvas(page).evaluate((el: HTMLCanvasElement) => {
		const d = el.getContext('2d')!.getImageData(0, 0, el.width, el.height).data;
		let n = 0;
		for (let i = 0; i < d.length; i += 4) if (d[i] < 128) n++;
		return n;
	});

test('an action records a filter and plays it back', async ({ page }) => {
	await stubTauri(page);
	await ready(page);
	for (let i = 0; i < 4; i++) await page.keyboard.press(']');
	await scribble(page, 0.4);
	await expect.poll(() => dark(page)).toBeGreaterThan(0);
	const drawn = await dark(page);
	await page.getByRole('button', { name: 'Actions', exact: true }).click();
	const panel = page.getByRole('dialog', { name: 'Actions' });
	await panel.getByRole('button', { name: 'Record' }).click();
	await expect(panel.getByText('Recording: 0 steps so far')).toBeVisible();
	await page.getByRole('button', { name: 'Adjust', exact: true }).click();
	await page
		.getByRole('radiogroup', { name: 'Adjustment' })
		.getByRole('radio', { name: 'Filters' })
		.click();
	await page.getByRole('combobox', { name: 'Filter', exact: true }).selectOption('invert');
	await page.getByRole('button', { name: 'Apply', exact: true }).click();
	await expect.poll(() => dark(page)).toBe(0);
	await expect(panel.getByText('Recording: 1 step so far')).toBeVisible();
	await panel.getByRole('button', { name: 'Stop and keep' }).click();
	await expect(panel.getByRole('group', { name: 'Action 1' })).toBeVisible();
	// undone, then played: inverted again
	await page.getByRole('button', { name: 'Undo' }).click();
	await expect.poll(() => dark(page)).toBe(drawn);
	await panel
		.getByRole('group', { name: 'Action 1' })
		.getByRole('button', { name: 'Play' })
		.click();
	await expect.poll(() => dark(page)).toBe(0);
});
