import { expect, test, type Page } from '@playwright/test';
import { canvas, ready, stubTauri } from './helpers';

// The brush paints in a blend mode: a Multiply stroke over red darkens the red (a Normal one
// would cover it), and the Mode menu is the brush's, not the eraser's.

async function line(page: Page, from: [number, number], to: [number, number]) {
	const b = (await canvas(page).boundingBox())!;
	await page.mouse.move(b.x + b.width * from[0], b.y + b.height * from[1]);
	await page.mouse.down();
	await page.mouse.move(b.x + b.width * to[0], b.y + b.height * to[1], { steps: 25 });
	await page.mouse.up();
}

/** the pixels down the canvas's middle column, rows y0–y1 (fractions) */
async function column(page: Page, y0: number, y1: number) {
	return canvas(page).evaluate(
		(el: HTMLCanvasElement, [y0, y1]) => {
			const top = Math.round(el.height * y0);
			const h = Math.round(el.height * (y1 - y0));
			const d = el.getContext('2d')!.getImageData(el.width >> 1, top, 1, h).data;
			const px: number[][] = [];
			for (let i = 0; i < d.length; i += 4) px.push([d[i], d[i + 1], d[i + 2]]);
			return px;
		},
		[y0, y1]
	);
}

const darkRed = (px: number[][]) => px.filter(([r, g, b]) => r - g > 40 && r - b > 40 && r < 200);

for (const mode of ['normal', 'multiply'] as const)
	test(`brush mode ${mode}: a grey stroke across a red band`, async ({ page }) => {
		await stubTauri(page);
		await ready(page);
		const undo = page.getByRole('button', { name: 'Undo' });
		// a solid ink (the pencil's grain lets what's under it show), wide: the column looked
		// at is well inside the grey stroke, not its soft edge
		await page.getByRole('tab', { name: /^Brushes/ }).click();
		await page.getByLabel('Brush category').selectOption({ label: 'Inks & pens' });
		await page
			.getByRole('list', { name: 'Brushes' })
			.getByRole('button', { name: 'Inker 1', exact: true })
			.click();
		for (let i = 0; i < 6; i++) await page.keyboard.press(']');
		await page.getByRole('radio', { name: 'Colour #e8492f' }).click();
		await line(page, [0.2, 0.4], [0.8, 0.4]);
		await expect(undo).toBeEnabled();
		const modeMenu = page.getByRole('button', { name: 'Mode', exact: true });
		await expect(modeMenu).toBeVisible();
		await modeMenu.click();
		await page
			.getByRole('listbox', { name: 'Mode' })
			.getByRole('option', { name: mode === 'normal' ? 'Normal' : 'Multiply', exact: true })
			.click();
		await page.getByRole('radio', { name: 'Colour #6b6a70' }).click();
		await line(page, [0.5, 0.25], [0.5, 0.55]);
		await expect
			.poll(async () => darkRed(await column(page, 0.36, 0.44)).length)
			[mode === 'multiply' ? 'toBeGreaterThan' : 'toBe'](0);
	});

test('the Mode menu is the brush’s: not shown for the eraser', async ({ page }) => {
	await stubTauri(page);
	await ready(page);
	const modeMenu = page.getByRole('button', { name: 'Mode', exact: true });
	await expect(modeMenu).toBeVisible();
	await page.getByRole('button', { name: /^Eraser \(/ }).click();
	await expect(modeMenu).toBeHidden();
	await page.getByRole('button', { name: /^Brush \(/ }).click();
	await expect(modeMenu).toBeVisible();
});
