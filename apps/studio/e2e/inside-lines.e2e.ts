import { expect, test, type Page } from '@playwright/test';
import { canvas, ready, stubTauri } from './helpers';

// A reference layer (its menu): brush strokes on other layers stay inside the shape of its
// lines they start in. And a filled shape filled again takes the new colour.

async function line(page: Page, from: [number, number], to: [number, number]) {
	const b = (await canvas(page).boundingBox())!;
	await page.mouse.move(b.x + b.width * from[0], b.y + b.height * from[1]);
	await page.mouse.down();
	await page.mouse.move(b.x + b.width * to[0], b.y + b.height * to[1], { steps: 30 });
	await page.mouse.up();
}

/** the canvas's colour at (x, y), as fractions of its size */
function at(page: Page, x: number, y: number) {
	return canvas(page).evaluate(
		(el: HTMLCanvasElement, [x, y]) => {
			const d = el
				.getContext('2d')!
				.getImageData(Math.round(el.width * x), Math.round(el.height * y), 1, 1).data;
			return [d[0], d[1], d[2]];
		},
		[x, y]
	);
}

const red = ([r, g, b]: number[]) => r - g > 80 && r - b > 80;
const grey = ([r, g, b]: number[]) => r < 160 && Math.abs(r - g) < 20 && Math.abs(r - b) < 20;

async function inker(page: Page) {
	await page.getByRole('tab', { name: /^Brushes/ }).click();
	await page.getByLabel('Brush category').selectOption({ label: 'Inks & pens' });
	await page
		.getByRole('list', { name: 'Brushes' })
		.getByRole('button', { name: 'Inker 1', exact: true })
		.click();
	for (let i = 0; i < 4; i++) await page.keyboard.press(']');
}

test('a reference layer keeps colouring inside its lines', async ({ page }) => {
	await stubTauri(page);
	await ready(page);
	await inker(page);
	// a wall of line art down the middle, edge to edge
	await page.getByRole('radio', { name: 'Colour #6b6a70' }).click();
	await line(page, [0.5, 0.0], [0.5, 1.0]);
	await page.getByRole('tab', { name: /Layers/ }).click();
	const rows = page.locator('[data-layer-row]');
	await expect(rows).toHaveCount(1);
	// (top to bottom: the lines stay the bottom row)
	const lines = rows.last();
	// its menu: make it the reference
	await lines.click({ button: 'right' });
	await page.getByRole('menuitemcheckbox', { name: 'Reference: colour inside its lines' }).click();
	await expect(lines.getByRole('img', { name: 'Reference layer' })).toBeVisible();
	// colour on a new layer: a stroke begun left of the wall stops at it
	await page.getByRole('button', { name: 'New layer' }).click();
	await expect(rows).toHaveCount(2);
	await page.getByRole('radio', { name: 'Colour #e8492f' }).click();
	await line(page, [0.2, 0.5], [0.85, 0.5]);
	await expect.poll(async () => red(await at(page, 0.3, 0.5))).toBe(true);
	expect(red(await at(page, 0.75, 0.5))).toBe(false);
	// the menu again: off, and the next stroke goes across
	await lines.click({ button: 'right' });
	const item = page.getByRole('menuitemcheckbox', { name: 'Reference: colour inside its lines' });
	await expect(item).toHaveAttribute('aria-checked', 'true');
	await item.click();
	await expect(lines.getByRole('img', { name: 'Reference layer' })).toBeHidden();
	await rows.first().click();
	await line(page, [0.2, 0.7], [0.85, 0.7]);
	await expect.poll(async () => red(await at(page, 0.75, 0.7))).toBe(true);
});

test('a filled shape filled again takes the new colour', async ({ page }) => {
	await stubTauri(page);
	await ready(page);
	await page.getByRole('button', { name: 'Fill (G)' }).click();
	const b = (await canvas(page).boundingBox())!;
	await page.getByRole('radio', { name: 'Colour #e8492f' }).click();
	await page.mouse.click(b.x + b.width * 0.5, b.y + b.height * 0.5);
	await expect.poll(async () => red(await at(page, 0.5, 0.5))).toBe(true);
	await page.getByRole('radio', { name: 'Colour #6b6a70' }).click();
	await page.mouse.click(b.x + b.width * 0.5, b.y + b.height * 0.5);
	await expect.poll(async () => grey(await at(page, 0.5, 0.5))).toBe(true);
});

test('the fill closes gaps: three sizes or your own, kept for next time', async ({ page }) => {
	await stubTauri(page);
	await ready(page);
	await page.getByRole('button', { name: 'Fill (G)' }).click();
	const gaps = page.getByRole('combobox', { name: 'Gaps' });
	await expect(gaps).toHaveValue('medium');
	await expect(page.getByLabel('Custom gap size')).toBeHidden();
	await gaps.selectOption('custom');
	const slider = page.getByLabel('Custom gap size');
	await slider.fill('100');
	await expect(page.getByRole('img', { name: 'A gap of 30 px' })).toBeVisible();
	await slider.fill('50');
	await expect(page.getByRole('img', { name: 'A gap of 15 px' })).toBeVisible();
	await page.reload();
	await ready(page);
	await page.getByRole('button', { name: 'Fill (G)' }).click();
	await expect(page.getByRole('combobox', { name: 'Gaps' })).toHaveValue('custom');
	await expect(page.getByRole('img', { name: 'A gap of 15 px' })).toBeVisible();
});

test('selecting: a + or − by the pointer while Shift or Alt adds or takes away', async ({
	page
}) => {
	await stubTauri(page);
	await ready(page);
	await page.keyboard.press('m');
	const b = (await canvas(page).boundingBox())!;
	await page.mouse.move(b.x + b.width * 0.4, b.y + b.height * 0.4);
	const badge = page.getByTestId('select-op');
	await expect(badge).toBeHidden();
	await page.keyboard.down('Shift');
	await expect(badge).toHaveText('+');
	await page.keyboard.up('Shift');
	await expect(badge).toBeHidden();
	await page.keyboard.down('Alt');
	await expect(badge).toHaveText('−');
	await page.keyboard.up('Alt');
	await expect(badge).toBeHidden();
});
