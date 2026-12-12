import { expect, test } from '@playwright/test';

test('/warmup: a 3-minute warm-up plays its rounds and ends with the summary', async ({ page }) => {
	await page.goto('/warmup');
	await expect(page.getByRole('heading', { level: 1 })).toHaveText('Warm-up');
	await expect(page.getByRole('list', { name: 'Warm-up drills' }).locator('li')).toHaveCount(6);
	await page.getByRole('radio', { name: '3 minutes' }).click();
	// only ghosted lines: untick the others
	for (const name of [
		'Ellipse pages',
		'Angle matching',
		'Line weight',
		'Four corner marks',
		'30-second gesture'
	])
		await page.getByRole('checkbox', { name: new RegExp(name) }).uncheck();
	await page.getByRole('button', { name: /Warm up/ }).click();
	const rounds = 4;
	for (let r = 1; r <= rounds; r++) {
		await expect(page.getByLabel(`Round ${r} of ${rounds}`)).toBeVisible();
		await expect(page.getByRole('heading', { level: 1 })).toHaveText('Warm-up · Ghosted lines');
		await expect(page.getByLabel(/Drawing canvas/)).toHaveAttribute('data-ready', 'true', {
			timeout: 15_000
		});
		await page.getByRole('button', { name: /Skip round/ }).click();
		await expect(page.getByRole('status')).toContainText(`Round ${r}:`, { timeout: 15_000 });
		await page.getByRole('button', { name: r === rounds ? /See results/ : /Next round/ }).click();
	}
	await expect(page.getByTestId('warmup-line')).toContainText('Your first warm-up');
	await expect(page.getByTestId('warmup-streak')).toHaveText('1');
	await expect(page.getByRole('heading', { level: 1 })).toHaveText('Warmed up');
	// the warm-up is kept with the drill results
	const kept = await page.evaluate(() => JSON.parse(localStorage.getItem('pp.drills') ?? '[]'));
	expect(kept.map((r: { id: string }) => r.id)).toEqual(['ghosted-lines', 'warm-up']);
});

test('the warm-up is offered on Home and on Drills', async ({ page }) => {
	await page.goto('/');
	await expect(page.getByRole('link', { name: 'Warm up first' })).toHaveAttribute(
		'href',
		'/warmup'
	);
	await page.goto('/drills');
	await expect(page.getByRole('link', { name: /Warm up/ })).toHaveAttribute('href', '/warmup');
});
