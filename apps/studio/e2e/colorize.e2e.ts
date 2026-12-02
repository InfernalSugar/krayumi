import { expect, test } from '@playwright/test';
import { canvas, ready, stubTauri } from './helpers';

// Colorize mask: a few scribbles of colour on the hints layer flat a whole line drawing,
// each closed shape its own colour; Done hides the hints and keeps the flats.

test('colorize mask: hints flat the line drawing, Done keeps the flats', async ({ page }) => {
	await stubTauri(page);
	await ready(page);
	const b = (await canvas(page).boundingBox())!;
	const at = (x: number, y: number) => [b.x + b.width * x, b.y + b.height * y] as const;
	/** a closed box (one stroke), in fractions of the canvas */
	const box = async (x0: number, y0: number, x1: number, y1: number) => {
		await page.mouse.move(...at(x0, y0));
		await page.mouse.down();
		for (const [x, y] of [
			[x1, y0],
			[x1, y1],
			[x0, y1],
			[x0, y0]
		])
			await page.mouse.move(...at(x, y), { steps: 12 });
		await page.mouse.up();
	};
	const scrib = async (x: number, y: number) => {
		await page.mouse.move(...at(x, y));
		await page.mouse.down();
		await page.mouse.move(...at(x + 0.03, y + 0.01), { steps: 6 });
		await page.mouse.up();
	};
	const px = (x: number, y: number) =>
		canvas(page).evaluate(
			(el: HTMLCanvasElement, [x, y]) => [
				...el
					.getContext('2d')!
					.getImageData(Math.round(el.width * x), Math.round(el.height * y), 1, 1)
					.data.slice(0, 3)
			],
			[x, y]
		);
	const paper = await px(0.3, 0.45);
	await box(0.2, 0.3, 0.4, 0.6);
	await box(0.5, 0.3, 0.7, 0.6);

	await page.getByRole('button', { name: 'Fill (G)' }).click();
	await page.getByRole('button', { name: 'Colorize mask' }).click();
	await expect(page.getByText('Scribble a little colour')).toBeVisible();
	const card = page.getByRole('group', { name: 'Colorize mask' });
	await expect(card.getByRole('button', { name: 'Done' })).toBeVisible();

	// a hint in each box, in two colours
	const swatches = page.getByRole('radiogroup', { name: 'Colour' }).getByRole('radio');
	await swatches.nth(2).click();
	await scrib(0.25, 0.45);
	await swatches.nth(5).click();
	await scrib(0.55, 0.45);
	// each box flats in its own colour (corners far from the scribbles), the outside too
	await expect.poll(() => px(0.38, 0.35), { timeout: 10_000 }).not.toEqual(paper);
	const left = await px(0.38, 0.35);
	await expect.poll(() => px(0.68, 0.35)).not.toEqual(paper);
	expect(await px(0.68, 0.35)).not.toEqual(left);

	// Done: the hints hide, the flats stay; Edit hints comes back
	await card.getByRole('button', { name: 'Done' }).click();
	await expect(card.getByRole('button', { name: 'Edit hints' })).toBeVisible();
	expect(await px(0.38, 0.35)).toEqual(left);

	// Remove mask: the hints layer goes, the flats stay
	await card.getByRole('button', { name: 'Remove mask' }).click();
	await expect(card).toHaveCount(0);
	expect(await px(0.38, 0.35)).toEqual(left);
});
