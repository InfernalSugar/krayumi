import { expect, test, type Locator, type Page } from '@playwright/test';
import { ready, scribble, stubTauri } from './helpers';

// Pop-ups float over the app, whole and on top, whatever the size of the bar or the
// timeline they open from; and they close (Escape, a press outside, ×).

const NEW = { settings: { uiLayout: 'new' } };

/** Whether every corner and the middle of the box is the pop-up itself (on screen, not cut
 * off by the bar it's in, nothing over it). */
async function wholeAndOnTop(page: Page, pop: Locator) {
	const b = (await pop.boundingBox())!;
	const vp = page.viewportSize()!;
	expect(b.x).toBeGreaterThanOrEqual(0);
	expect(b.y).toBeGreaterThanOrEqual(0);
	expect(b.x + b.width).toBeLessThanOrEqual(vp.width);
	expect(b.y + b.height).toBeLessThanOrEqual(vp.height);
	const points = [
		[b.x + 6, b.y + 6],
		[b.x + b.width - 6, b.y + 6],
		[b.x + 6, b.y + b.height - 6],
		[b.x + b.width - 6, b.y + b.height - 6],
		[b.x + b.width / 2, b.y + b.height / 2]
	];
	const hits = await pop.evaluate(
		(el, pts) => pts.map(([x, y]) => el.contains(document.elementFromPoint(x, y))),
		points
	);
	expect(hits, `every point of the pop-up is it: ${JSON.stringify(points)}`).toEqual(
		points.map(() => true)
	);
}

for (const height of [720, 900])
	test(`frame tools (window ${height} high): whole above the timeline, and they close`, async ({
		page
	}) => {
		await page.setViewportSize({ width: 1280, height });
		await stubTauri(page, NEW);
		await ready(page);
		await scribble(page, 0.3);
		const tl = page.getByRole('region', { name: 'Timeline' });
		const open = async () => {
			await page.getByRole('button', { name: /^Frames: / }).click();
			await page.getByRole('button', { name: 'More frame tools…', exact: true }).click();
			const pop = page.getByRole('group', { name: 'Frame tools' });
			await expect(pop).toBeVisible();
			return pop;
		};
		let pop = await open();
		await wholeAndOnTop(page, pop);
		// over the canvas, not squeezed into the timeline
		const tb = (await tl.boundingBox())!;
		const pb = (await pop.boundingBox())!;
		expect(pb.y + pb.height).toBeLessThanOrEqual(tb.y + 1);
		for (const name of ['Copy', 'Duplicate', 'Reverse', 'Cycle', 'Boil'])
			await expect(pop.getByRole('button', { name, exact: true })).toBeInViewport({ ratio: 1 });
		// Escape
		await page.keyboard.press('Escape');
		await expect(pop).toBeHidden();
		// a press outside (the page's header)
		pop = await open();
		await page.mouse.click(tb.x + tb.width / 2, 8);
		await expect(pop).toBeHidden();
		// ×
		pop = await open();
		await pop.getByRole('button', { name: 'Close frame tools' }).click();
		await expect(pop).toBeHidden();
		// a press inside keeps it
		pop = await open();
		await pop.getByRole('button', { name: 'Copy', exact: true }).click();
		await expect(pop).toContainText('Copied');
		await expect(pop).toBeVisible();
	});

test('the colour wheel opens the picker whole, over the canvas, and it closes', async ({
	page
}) => {
	await page.setViewportSize({ width: 1280, height: 720 });
	await stubTauri(page, NEW);
	await ready(page);
	const wheel = page.getByRole('button', { name: 'More colours' });
	await wheel.click();
	await expect(wheel).toHaveAttribute('aria-expanded', 'true');
	const pop = page.locator('.pop-anchor .pop');
	await expect(pop).toBeVisible();
	await wholeAndOnTop(page, pop);
	const wb = (await wheel.boundingBox())!;
	const pb = (await pop.boundingBox())!;
	expect(pb.y).toBeGreaterThan(wb.y + wb.height - 1);
	await page.keyboard.press('Escape');
	await expect(pop).toBeHidden();
	await wheel.click();
	await expect(pop).toBeVisible();
	await wheel.click();
	await expect(pop).toBeHidden();
});
