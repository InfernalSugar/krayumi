import { expect, test } from '@playwright/test';
import { canvas, ready, scribble, stubTauri } from './helpers';

// The effects inside the paint: a colour overlay turns the paint the overlay's colour
// (not the paper around it), kept in the file, and undone in one step.

test('layer style: a colour overlay recolours the paint, kept in the file', async ({ page }) => {
	await stubTauri(page);
	await ready(page);
	for (let i = 0; i < 4; i++) await page.keyboard.press(']');
	await scribble(page, 0.4);
	/** green pixels on the canvas */
	const green = () =>
		canvas(page).evaluate((el: HTMLCanvasElement) => {
			const d = el.getContext('2d')!.getImageData(0, 0, el.width, el.height).data;
			let n = 0;
			for (let i = 0; i < d.length; i += 4)
				if (d[i + 1] - d[i] > 60 && d[i + 1] - d[i + 2] > 60) n++;
			return n;
		});
	expect(await green()).toBe(0);
	await page.getByRole('tab', { name: /Layers/ }).click();
	await page.getByText('Layer style').click();
	await page.getByRole('button', { name: 'Colour overlay', exact: true }).click();
	await page.getByLabel('Colour overlay colour').fill('#00ff00');
	await page.getByLabel('Colour overlay colour').blur();
	await expect.poll(green).toBeGreaterThan(100);
	const painted = await green();
	// the other inner effects are there to switch on too
	for (const name of [
		'Inner shadow',
		'Inner glow',
		'Bevel and emboss',
		'Satin',
		'Gradient overlay'
	])
		await expect(page.getByRole('button', { name, exact: true })).toBeVisible();
	await page.getByRole('button', { name: 'Pattern overlay', exact: true }).click();
	await expect(page.getByLabel('Pattern overlay kind')).toBeVisible();
	await page.keyboard.press('Control+z');
	// saved and opened again: still green
	await page.keyboard.press('Control+s');
	await expect(page.getByTestId('project-name')).not.toHaveText('', { timeout: 20_000 });
	await page.keyboard.press('Control+o');
	await expect.poll(async () => Math.abs((await green()) - painted)).toBeLessThan(painted * 0.05);
});
