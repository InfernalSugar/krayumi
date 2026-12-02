import { expect, test } from '@playwright/test';
import { canvas, ready, stubTauri } from './helpers';

// Drawing assistants: with parallel lines across, a sloping stroke on a layer with
// Guide snap comes out level; taken away, strokes go where they're drawn again.

test('parallel lines: a sloping stroke comes out level', async ({ page }) => {
	await stubTauri(page);
	await ready(page);
	await page.getByRole('button', { name: 'Guides', exact: true }).click();
	const g = page.getByRole('group', { name: 'Guides' });
	await g.getByLabel('Add an assistant').selectOption('parallel');
	await expect(page.getByTestId('assistant')).toHaveAttribute('data-kind', 'parallel');
	await g.getByRole('button', { name: 'Guide snap' }).click();
	await expect(g.getByRole('button', { name: 'Guide snap' })).toHaveAttribute(
		'aria-pressed',
		'true'
	);
	const b = (await canvas(page).boundingBox())!;
	const at = (x: number, y: number) => [b.x + b.width * x, b.y + b.height * y] as const;
	await page.mouse.move(...at(0.2, 0.4));
	await page.mouse.down();
	await page.mouse.move(...at(0.8, 0.5), { steps: 30 });
	await page.mouse.up();
	/** the rows with ink, top to bottom */
	const rows = () =>
		canvas(page).evaluate((el: HTMLCanvasElement) => {
			const d = el.getContext('2d')!.getImageData(0, 0, el.width, el.height).data;
			const inked: number[] = [];
			for (let y = 0; y < el.height; y++)
				for (let x = 0; x < el.width; x++)
					if (d[(y * el.width + x) * 4] < 128) {
						inked.push(y / el.height);
						break;
					}
			return [inked[0], inked[inked.length - 1]];
		});
	await expect.poll(async () => (await rows())[0]).toBeGreaterThan(0);
	const [top, bottom] = await rows();
	// level at the stroke's start (0.4 down), not sloping to 0.5
	expect(bottom - top).toBeLessThan(0.03);
	expect(Math.abs(top - 0.4)).toBeLessThan(0.03);
	// taken away: no assistant drawn
	await g.getByRole('button', { name: 'Remove assistant 1' }).click();
	await expect(page.getByTestId('assistant')).toHaveCount(0);
});
