import { expect, test, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';

const canvas = (page: Page) => page.getByLabel(/Drawing canvas/);

/** pixels darker than paper in the box (fractions of the canvas) */
const inked = (page: Page, box = [0, 0, 1, 1]) =>
	canvas(page).evaluate((c: HTMLCanvasElement, [x0, y0, x1, y1]) => {
		const [x, y] = [Math.round(x0 * c.width), Math.round(y0 * c.height)];
		const [w, h] = [Math.round((x1 - x0) * c.width), Math.round((y1 - y0) * c.height)];
		const d = c.getContext('2d')!.getImageData(x, y, w, h).data;
		let n = 0;
		for (let i = 0; i < d.length; i += 4) if (Math.min(d[i], d[i + 1], d[i + 2]) < 225) n++;
		return n;
	}, box);

async function pick(page: Page, name: string) {
	await page.getByRole('searchbox', { name: 'Search brushes' }).fill(name);
	await page.locator('button.brush', { hasText: name }).first().click();
	await expect(page.locator('.brush-name')).toHaveText(name);
}

test('Studio sets: a watercolour wash settles with a bleed; a stamp is one picture where you tap', async ({
	page
}) => {
	await page.goto('/draw');
	await expect(canvas(page)).toHaveAttribute('data-ready', 'true', { timeout: 15_000 });
	await page.getByRole('tab', { name: /^Brushes/ }).click();

	// a wash across the top half
	await pick(page, 'Bleeding wash');
	const b = (await canvas(page).boundingBox())!;
	const at = (fx: number, fy: number) => [b.x + b.width * fx, b.y + b.height * fy] as const;
	await page.mouse.move(...at(0.2, 0.25));
	await page.mouse.down();
	for (let i = 1; i <= 25; i++) await page.mouse.move(...at(0.2 + i * 0.024, 0.25));
	await page.mouse.up();
	await expect.poll(() => inked(page, [0.15, 0.1, 0.85, 0.4])).toBeGreaterThan(500);
	if (process.env.STUDIO_SHOTS)
		await page.screenshot({ path: `${process.env.STUDIO_SHOTS}/wash.png` });

	// a star stamp: a tap puts one star down, nothing along a line
	await pick(page, 'Star stamp');
	const before = await inked(page, [0, 0.55, 1, 1]);
	await page.mouse.move(...at(0.5, 0.75));
	await page.mouse.down();
	await page.mouse.move(...at(0.501, 0.751));
	await page.mouse.up();
	await expect.poll(() => inked(page, [0.4, 0.6, 0.6, 0.9])).toBeGreaterThan(30);
	expect(await inked(page, [0, 0.55, 0.3, 1])).toBe(0);
	expect(await inked(page, [0, 0.55, 1, 1])).toBeGreaterThan(before);
	if (process.env.STUDIO_SHOTS)
		await page.screenshot({ path: `${process.env.STUDIO_SHOTS}/stamp.png` });

	// one undo takes the stamp away again
	await page.keyboard.press('Control+z');
	await expect.poll(() => inked(page, [0.4, 0.6, 0.6, 0.9])).toBe(0);
});

test('brush packs: listed apart from the free brushes; a pack brush draws with its own pictures', async ({
	page
}) => {
	await page.goto('/draw');
	await expect(canvas(page)).toHaveAttribute('data-ready', 'true', { timeout: 15_000 });
	await page.getByRole('tab', { name: /^Brushes/ }).click();
	const menu = page.getByLabel('Brush category');
	// the packs sit under their own heading in the category menu
	const packs = menu.locator('optgroup[label="Brush packs"] option');
	expect(await packs.count()).toBeGreaterThan(5);
	await expect(
		menu.locator('optgroup[label="Brush packs"] option', { hasText: 'Stamps' })
	).toHaveCount(1);
	await menu.selectOption({ label: 'Stamps' });
	await expect(page.locator('button.brush')).toHaveCount(16);
	// a stamp's picture is one of the library's (fetched when first used)
	const pics = page.waitForResponse((r) => r.url().includes('/brushes/gen/') && r.ok());
	await page.locator('button.brush', { hasText: 'Heart stamp' }).click();
	await pics;
	const b = (await canvas(page).boundingBox())!;
	await page.mouse.move(b.x + b.width * 0.5, b.y + b.height * 0.5);
	await page.mouse.down();
	await page.mouse.up();
	await expect.poll(() => inked(page, [0.4, 0.4, 0.6, 0.6])).toBeGreaterThan(30);
});

// The private brush packs (their own repo; built into static/brushes/packs/, git-ignored):
// only where they are built. Their names come from their manifest, never from here.
const PACKS = new URL('../static/brushes/packs/', import.meta.url);
const packs = (() => {
	try {
		return JSON.parse(readFileSync(new URL('manifest.json', PACKS), 'utf8'));
	} catch {
		return null;
	}
})();

test('the private brush packs, when built: listed with the free sets; a pack stamp draws from its own folder', async ({
	page
}) => {
	test.skip(!packs, 'no private brush packs in this build');
	const own = new Set(
		JSON.parse(readFileSync(new URL('gen/manifest.json', PACKS), 'utf8')).map(
			(e: { id: string }) => e.id
		)
	);
	const stamp = packs.brushes.find(
		(b: { texture?: { stamp?: boolean; tip?: string } }) =>
			b.texture?.stamp && own.has(b.texture.tip)
	);
	const pack = packs.categories.find((c: { id: string }) => c.id === stamp.category);
	await page.goto('/draw');
	await expect(canvas(page)).toHaveAttribute('data-ready', 'true', { timeout: 15_000 });
	await page.getByRole('tab', { name: /^Brushes/ }).click();
	const menu = page.getByLabel('Brush category');
	await expect(menu.locator('optgroup[label="Brush packs"] option')).toHaveCount(
		6 + packs.categories.length
	);
	await menu.selectOption({ label: pack.name });
	const file = page.waitForResponse(
		(r) => r.url().endsWith(`/brushes/packs/${stamp.id}.myb`) && r.ok()
	);
	const pic = page.waitForResponse(
		(r) => r.url().includes(`/brushes/packs/gen/${stamp.texture.tip}.png`) && r.ok()
	);
	await page.locator('button.brush', { hasText: stamp.name }).first().click();
	await file;
	await pic;
	const b = (await canvas(page).boundingBox())!;
	await page.mouse.move(b.x + b.width * 0.5, b.y + b.height * 0.5);
	await page.mouse.down();
	await page.mouse.up();
	await expect.poll(() => inked(page, [0.4, 0.4, 0.6, 0.6])).toBeGreaterThan(30);
});

test('a stamp dragged out: shown faintly while the drag sizes it, painted once on release', async ({
	page
}) => {
	await page.goto('/draw');
	await expect(canvas(page)).toHaveAttribute('data-ready', 'true', { timeout: 15_000 });
	await page.getByRole('tab', { name: /^Brushes/ }).click();
	await page.getByLabel('Brush category').selectOption({ label: 'Stamps' });
	const pics = page.waitForResponse((r) => r.url().includes('/brushes/gen/') && r.ok());
	await page.locator('button.brush', { hasText: 'Heart stamp' }).click();
	await pics;
	const ghost = page.locator('canvas.stamp-ghost');
	const shown = () =>
		ghost.evaluate((c: HTMLCanvasElement) => {
			const d = c.getContext('2d')!.getImageData(0, 0, c.width, c.height).data;
			let n = 0;
			for (let i = 3; i < d.length; i += 4) if (d[i] > 20) n++;
			return n;
		});
	const b = (await canvas(page).boundingBox())!;
	const [x, y] = [b.x + b.width * 0.4, b.y + b.height * 0.5];
	await page.mouse.move(x, y);
	await page.mouse.down();
	for (let i = 1; i <= 20; i++) await page.mouse.move(x + i * 6, y);
	await expect.poll(shown).toBeGreaterThan(200);
	expect(await inked(page), 'nothing painted mid-drag').toBe(0);
	await page.mouse.up();
	await expect.poll(() => inked(page)).toBeGreaterThan(200);
	expect(await shown(), 'the preview goes').toBe(0);
});
