import { expect, test, type Page } from '@playwright/test';
import { calls, canvas, stubTauri } from './helpers';

// A project's colour space (S13-T03): a Display P3 project from home, its canvas, a picture
// imported into it (turned from sRGB into P3), saving, and its exports tagged P3. Then the
// same in a browser whose canvases only know sRGB (WebKitGTK on Linux): the canvas shows
// the P3 numbers converted.

/** a 64 × 36 PNG of one colour, made in the page */
async function solidPng(page: Page, rgb: [number, number, number]): Promise<Buffer> {
	const b64 = await page.evaluate(async ([r, g, b]) => {
		const c = new OffscreenCanvas(64, 36);
		const x = c.getContext('2d')!;
		x.fillStyle = `rgb(${r} ${g} ${b})`;
		x.fillRect(0, 0, 64, 36);
		const bytes = new Uint8Array(
			await (await c.convertToBlob({ type: 'image/png' })).arrayBuffer()
		);
		return btoa(String.fromCharCode(...bytes));
	}, rgb);
	return Buffer.from(b64, 'base64');
}

/** the canvas's centre pixel, as numbers in `space` (what the browser shows, there) */
const centre = (page: Page, space: 'srgb' | 'display-p3') =>
	canvas(page).evaluate((el: HTMLCanvasElement, space) => {
		const g = el.getContext('2d')!;
		const d = g.getImageData(el.width >> 1, el.height >> 1, 1, 1, { colorSpace: space }).data;
		return [d[0], d[1], d[2]];
	}, space);

const near = (a: number[], b: number[], by = 3) => a.every((v, i) => Math.abs(v - b[i]) <= by);

async function newP3(page: Page) {
	await page.setViewportSize({ width: 1440, height: 960 });
	await page.goto('/');
	await page.getByRole('button', { name: /Custom/ }).click();
	await page.getByLabel('Width').fill('640');
	await page.getByLabel('Height').fill('360');
	await page.getByTestId('custom-space').selectOption('display-p3');
	await page.getByRole('button', { name: 'Create' }).click();
	await expect(canvas(page)).toHaveAttribute('data-ready', 'true', { timeout: 15_000 });
	await expect(canvas(page)).toHaveAttribute('data-space', 'display-p3');
	expect(page.url()).toContain('space=display-p3');
}

async function importRed(page: Page) {
	await page.locator('#panel-layers input[type=file][accept="image/*"]').setInputFiles({
		name: 'red.png',
		mimeType: 'image/png',
		buffer: await solidPng(page, [255, 0, 0])
	});
	await expect(page.getByRole('tab', { name: /Layers/ })).toContainText('2 layers');
}

test('a Display P3 project: its canvas, an imported picture, saving and exporting', async ({
	page
}) => {
	await stubTauri(page);
	await newP3(page);
	// the browser here (Chromium) has P3 canvases: the canvas holds P3 numbers
	expect(
		await canvas(page).evaluate(
			(el: HTMLCanvasElement) => el.getContext('2d')!.getContextAttributes().colorSpace
		)
	).toBe('display-p3');
	await importRed(page);
	// sRGB's red, in P3 numbers (CSS: display-p3 0.9175 0.2003 0.1386), and shown as red
	await expect.poll(() => centre(page, 'display-p3')).toEqual([234, 51, 35]);
	expect(near(await centre(page, 'srgb'), [255, 0, 0])).toBe(true);

	// saved: the file says P3
	await page.keyboard.press('Control+s');
	await expect(page.getByTestId('project-name')).toHaveText('Walk cycle', { timeout: 20_000 });
	const header = await page.evaluate(async () => {
		const b = new Uint8Array(await (await fetch('/__packet')).arrayBuffer());
		const n = new DataView(b.buffer).getUint32(4, true);
		return JSON.parse(new TextDecoder().decode(b.subarray(8, 8 + n)));
	});
	expect(header.canvas).toEqual({ width: 640, height: 360, space: 'display-p3' });

	// exported: the PNG carries P3's chunks instead of sRGB's, the PSD its profile
	await page.getByRole('button', { name: 'Export' }).click();
	await page.getByRole('button', { name: /PNG picture/ }).click();
	await expect
		.poll(async () => (await calls(page)).filter((c) => c.cmd === 'export_write').length)
		.toBe(1);
	const types = await page.evaluate(() => {
		const b = (window as unknown as { __lastExport: Uint8Array }).__lastExport;
		const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
		const out: string[] = [];
		for (let at = 8; at + 8 <= b.length; at += 12 + v.getUint32(at))
			out.push(String.fromCharCode(...b.subarray(at + 4, at + 8)));
		return out;
	});
	expect(types).toContain('cICP');
	expect(types).toContain('iCCP');
	expect(types).not.toContain('sRGB');
	// the picture's numbers are the project's (P3), not the screen's
	const px = await page.evaluate(async () => {
		const b = (window as unknown as { __lastExport: Uint8Array }).__lastExport;
		const bmp = await createImageBitmap(new Blob([b as BlobPart]), {
			colorSpaceConversion: 'none'
		});
		const c = new OffscreenCanvas(bmp.width, bmp.height);
		const g = c.getContext('2d')!;
		g.drawImage(bmp, 0, 0);
		const d = g.getImageData(c.width >> 1, c.height >> 1, 1, 1).data;
		return [d[0], d[1], d[2]];
	});
	expect(near(px, [234, 51, 35])).toBe(true);
	await page.getByRole('button', { name: 'Export' }).click();
	await page.getByRole('button', { name: /Photoshop file/ }).click();
	await expect
		.poll(async () => (await calls(page)).filter((c) => c.cmd === 'export_write').length)
		.toBe(2);
	const res = await page.evaluate(() => {
		const b = (window as unknown as { __lastExport: Uint8Array }).__lastExport;
		const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
		return [v.getUint16(30 + 8), v.getUint32(30 + 12)];
	});
	expect(res).toEqual([1039, 3]);
	expect((await calls(page)).find((c) => c.cmd === 'colour_tags')?.json).toContain('display-p3');
});

test('a browser that only knows sRGB canvases shows a P3 project converted', async ({ page }) => {
	await stubTauri(page);
	// (as WebKitGTK: asked for a P3 canvas, it gives an sRGB one)
	await page.addInitScript(() => {
		const get = HTMLCanvasElement.prototype.getContext;
		HTMLCanvasElement.prototype.getContext = function (
			this: HTMLCanvasElement,
			kind: string,
			opts?: Record<string, unknown>
		) {
			if (opts && 'colorSpace' in opts) {
				const rest = { ...opts };
				delete rest.colorSpace;
				opts = rest;
			}
			return get.call(this, kind as '2d', opts);
		} as typeof get;
	});
	await newP3(page);
	expect(
		await canvas(page).evaluate(
			(el: HTMLCanvasElement) => el.getContext('2d')!.getContextAttributes().colorSpace
		)
	).toBe('srgb');
	await importRed(page);
	// the layer holds P3 numbers (sRGB's red made P3, from sRGB here); the canvas shows them
	// converted back: red
	await expect.poll(async () => near(await centre(page, 'srgb'), [255, 0, 0])).toBe(true);
});

test('Colours…: convert an sRGB drawing to P3 and back with undo, or keep its numbers', async ({
	page
}) => {
	await stubTauri(page);
	await page.setViewportSize({ width: 1440, height: 960 });
	await page.goto('/studio?new=640x360');
	await expect(canvas(page)).toHaveAttribute('data-ready', 'true', { timeout: 15_000 });
	await expect(canvas(page)).toHaveAttribute('data-space', 'srgb');
	// sRGB swatches are plain hex
	const swatch = page.getByRole('radiogroup', { name: 'Colour' }).getByRole('radio').first();
	expect(await swatch.getAttribute('style')).not.toContain('display-p3');
	await importRed(page);
	await expect.poll(() => centre(page, 'srgb')).toEqual([255, 0, 0]);

	const open = async () => {
		await page.getByRole('button', { name: 'File', exact: true }).click();
		await page.getByRole('button', { name: /^Colours…/ }).click();
		return page.getByRole('dialog', { name: 'Colours' });
	};
	// convert: the same red, as P3's numbers
	let d = await open();
	await d.getByRole('radio', { name: /Convert the colours/ }).check();
	await d.getByRole('button', { name: 'Change to Display P3' }).click();
	await expect(canvas(page)).toHaveAttribute('data-space', 'display-p3');
	await expect.poll(() => centre(page, 'display-p3')).toEqual([234, 51, 35]);
	expect(near(await centre(page, 'srgb'), [255, 0, 0])).toBe(true);
	// swatches are drawn as P3 colours now
	expect(await swatch.getAttribute('style')).toContain('color(display-p3');
	await expect(page.getByLabel('not saved')).toBeVisible();
	// undo: sRGB again, the same numbers as before
	await page.keyboard.press('Control+z');
	await expect(canvas(page)).toHaveAttribute('data-space', 'srgb');
	await expect.poll(() => centre(page, 'srgb')).toEqual([255, 0, 0]);
	// keep the numbers: (255, 0, 0) read as P3's red, outside sRGB
	d = await open();
	await d.getByRole('radio', { name: /Keep the numbers/ }).check();
	await d.getByRole('button', { name: 'Change to Display P3' }).click();
	await expect(canvas(page)).toHaveAttribute('data-space', 'display-p3');
	await expect.poll(() => centre(page, 'display-p3')).toEqual([255, 0, 0]);
});

test('print preview, gamut warning, and a TIFF for print', async ({ page }) => {
	await stubTauri(page);
	await page.setViewportSize({ width: 1440, height: 960 });
	await page.goto('/studio?new=640x360');
	await expect(canvas(page)).toHaveAttribute('data-ready', 'true', { timeout: 15_000 });
	await importRed(page);
	await expect.poll(() => centre(page, 'srgb')).toEqual([255, 0, 0]);
	const file = page.getByRole('button', { name: 'File', exact: true });
	const toggle = async (name: RegExp) => {
		await file.click();
		await page.getByRole('button', { name }).click();
	};
	// the stub's press prints everything at half brightness
	await toggle(/^Print preview/);
	await expect.poll(() => centre(page, 'srgb')).toEqual([128, 0, 0]);
	// what it can't print (its pure red), in grey
	await toggle(/^Gamut warning/);
	await expect.poll(() => centre(page, 'srgb')).toEqual([128, 128, 128]);
	// the warning alone: the rest as it is (here all of it is the red it can't print)
	await toggle(/^Print preview/);
	await expect.poll(() => centre(page, 'srgb')).toEqual([128, 128, 128]);
	await toggle(/^Gamut warning/);
	await expect.poll(() => centre(page, 'srgb')).toEqual([255, 0, 0]);
	// only what's shown changed: the drawing's numbers are as they were
	expect((await calls(page)).filter((c) => c.cmd === 'print_proof').length).toBeGreaterThan(0);

	// a TIFF for print: the press goes with the export
	await page.getByRole('button', { name: 'Export', exact: true }).click();
	await page.getByRole('button', { name: /^Animation…/ }).click();
	const dlg = page.getByRole('dialog', { name: 'Export the animation' });
	await dlg.getByRole('radio', { name: /^TIFF/ }).click();
	await dlg.getByLabel(/For print/).check();
	await dlg.getByLabel('Printed on').selectOption('gracol');
	await dlg.getByRole('button', { name: 'Export…' }).click();
	await expect
		.poll(async () => (await calls(page)).some((c) => c.cmd === 'export_begin'))
		.toBe(true);
	const begin = JSON.parse((await calls(page)).find((c) => c.cmd === 'export_begin')!.json!).spec;
	expect(begin).toMatchObject({
		format: 'tiff',
		print: { press: 'gracol', profile: null, relative: false }
	});
});

test('the colour panel shows the colour’s printer inks for the export’s paper', async ({
	page
}) => {
	await stubTauri(page);
	await page.setViewportSize({ width: 1440, height: 960 });
	await page.goto('/studio?new=640x360');
	await expect(canvas(page)).toHaveAttribute('data-ready', 'true', { timeout: 15_000 });
	await page.getByRole('tab', { name: 'Colour', exact: true }).click();
	const inks = page.getByTestId('inks');
	await expect(inks).toContainText('M 92%');
	await expect(inks).toContainText('Y 85%');
	await expect(inks).toContainText('FOGRA39');
	const asked = (await calls(page)).filter((c) => c.cmd === 'print_inks').at(-1)!;
	expect(JSON.parse(asked.json!)).toMatchObject({ space: 'srgb', press: 'fogra39' });
});

test('16 bits a channel: saved and opened at 16 bits, frames kept at 16 bits', async ({ page }) => {
	await stubTauri(page);
	await page.setViewportSize({ width: 1440, height: 960 });
	await page.goto('/studio?new=640x360');
	await expect(canvas(page)).toHaveAttribute('data-ready', 'true', { timeout: 15_000 });
	await importRed(page);
	await page.getByRole('button', { name: 'File', exact: true }).click();
	await page.getByRole('button', { name: /^16 bits a channel/ }).click();
	await page.keyboard.press('Control+s');
	await expect(page.getByTestId('project-name')).toHaveText('Walk cycle', { timeout: 20_000 });
	// the file: 16-bit
	const header = await page.evaluate(async () => {
		const b = new Uint8Array(await (await fetch('/__packet')).arrayBuffer());
		const n = new DataView(b.buffer).getUint32(4, true);
		return JSON.parse(new TextDecoder().decode(b.subarray(8, 8 + n)));
	});
	expect(header.canvas.depth).toBe(16);
	// the frames put away: 16-bit tiles (their count's top bit), and none at 8 bits
	const counts = await page.evaluate(() =>
		[...(window as unknown as { __frames: Map<number, Uint8Array> }).__frames.values()].map((b) =>
			new DataView(b.buffer, b.byteOffset).getUint32(0, true)
		)
	);
	const drawn = counts.filter((c) => (c & 0x7fffffff) > 0);
	expect(drawn.length).toBeGreaterThan(0);
	expect(drawn.every((c) => c >= 0x80000000)).toBe(true);
	// opened again: 16-bit, and the picture as it was
	await page.keyboard.press('Control+o');
	const ask = page.getByRole('dialog', { name: 'Save before opening another project?' });
	await ask
		.getByRole('button', { name: 'No' })
		.click({ timeout: 3000 })
		.catch(() => {});
	await expect(page.getByRole('tab', { name: /Layers/ })).toContainText('2 layers');
	await expect.poll(() => centre(page, 'srgb')).toEqual([255, 0, 0]);
	await page.getByRole('button', { name: 'File', exact: true }).click();
	await expect(page.getByRole('button', { name: /^16 bits a channel/ })).toHaveAttribute(
		'aria-pressed',
		'true'
	);
});
