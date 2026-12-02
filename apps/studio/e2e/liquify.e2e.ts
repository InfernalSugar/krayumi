import { expect, test, type Page } from '@playwright/test';
import { canvas, ready, scribble, stubTauri } from './helpers';

// Liquify's modes: a twirl held still keeps turning the paint, and undoes in one step.

const picture = (page: Page) =>
	canvas(page).evaluate((el: HTMLCanvasElement) => {
		const d = el.getContext('2d')!.getImageData(0, 0, el.width, el.height).data;
		let h = 0;
		for (let i = 0; i < d.length; i += 4) h = (h * 31 + d[i]) | 0;
		return h;
	});

test('twirl held still turns the paint, and undoes in one step', async ({ page }) => {
	await stubTauri(page);
	await ready(page);
	await scribble(page, 0.4);
	const before = await picture(page);
	await page.getByRole('button', { name: /^Liquify/ }).click();
	const opts = page.getByRole('group', { name: 'Liquify' });
	await opts.getByLabel('Liquify mode').selectOption('twirl-left');
	await expect(opts.getByText('Distortion')).toBeVisible();
	await expect(opts.getByRole('button', { name: 'Pressure' })).toHaveAttribute(
		'aria-pressed',
		'true'
	);
	const box = (await canvas(page).boundingBox())!;
	await page.mouse.move(box.x + box.width * 0.4, box.y + box.height * 0.42);
	await page.mouse.down();
	await page.waitForTimeout(600);
	await page.mouse.up();
	await expect.poll(() => picture(page)).not.toBe(before);
	await page.getByRole('button', { name: 'Undo' }).click();
	await expect.poll(() => picture(page)).toBe(before);
	// reconstruct has no distortion
	await opts.getByLabel('Liquify mode').selectOption('reconstruct');
	await expect(opts.getByText('Distortion')).toHaveCount(0);
});
