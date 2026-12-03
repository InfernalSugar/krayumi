import { expect, test } from '@playwright/test';
import { ink, ready, scribble, stubTauri } from './helpers';

// The timeline: F5, F6, F7 and Shift+F5, F6; picking several drawings to hold or move them
// together; the in and out points on the ruler; N following the hold (a setting).

test('F6, F7, F5, Shift+F5 and Shift+F6 on the timeline', async ({ page }) => {
	await stubTauri(page);
	await ready(page);
	const tl = page.getByRole('region', { name: 'Timeline' });
	const frameNo = tl.getByTestId('frame');
	await scribble(page, 0.3);
	await expect(tl.getByRole('button', { name: /drawing 1, frame 1$/ })).toBeVisible();
	// F5 twice: drawing 1 held three frames
	await page.keyboard.press('F5');
	await page.keyboard.press('F5');
	await expect(tl.getByRole('button', { name: /drawing 1, frame 1–3$/ })).toBeVisible();
	// F6 on frame 3: a copy of drawing 1 starts there (with its line)
	await tl.getByRole('button', { name: 'Frame 3', exact: true }).click();
	await page.keyboard.press('F6');
	await expect(tl.getByRole('button', { name: /drawing 1, frame 1–2$/ })).toBeVisible();
	await expect(tl.getByRole('button', { name: /drawing 2, frame 3$/ })).toBeVisible();
	await expect(frameNo).toHaveText('3');
	await expect.poll(() => ink(page, 0, 0.45)).toBeGreaterThan(50);
	// F7 on frame 3 (a key): a blank key on frame 4
	await page.keyboard.press('F7');
	await expect(frameNo).toHaveText('4');
	await expect(tl.getByRole('button', { name: /drawing 3, frame 4$/ })).toBeVisible();
	await expect.poll(() => ink(page, 0, 1)).toBe(0);
	// Shift+F6: the blank key goes, drawing 2 holds over frame 4
	await page.keyboard.press('Shift+F6');
	await expect(tl.getByRole('button', { name: /drawing 2, frame 3–4$/ })).toBeVisible();
	// Shift+F5: a frame less
	await page.keyboard.press('Shift+F5');
	await expect(tl.getByRole('button', { name: /drawing 2, frame 3$/ })).toBeVisible();
});

test('N starts one frame long; the setting makes it follow the hold', async ({ page }) => {
	await stubTauri(page);
	await ready(page);
	const tl = page.getByRole('region', { name: 'Timeline' });
	await scribble(page, 0.3);
	await page.keyboard.press('F5');
	await expect(tl.getByRole('button', { name: /drawing 1, frame 1–2$/ })).toBeVisible();
	await tl.getByRole('button', { name: 'Frame 1', exact: true }).click();
	await page.keyboard.press('n');
	await expect(tl.getByRole('button', { name: /drawing 2, frame 3$/ })).toBeVisible();
	// switched on in Settings: the next one is held two frames, as drawing 1 is
	await page.getByRole('button', { name: 'Settings', exact: true }).click();
	await page.getByRole('tab', { name: 'Animation', exact: true }).click();
	await page.getByLabel(/A new drawing \(N\) is held as long/).check();
	await page.keyboard.press('Escape');
	await tl.getByRole('button', { name: 'Frame 1', exact: true }).click();
	await page.keyboard.press('n');
	// (drawings are numbered in order: the new one is 2, the one after it now 3)
	await expect(tl.getByRole('button', { name: /drawing 2, frame 3–4$/ })).toBeVisible();
	await expect(tl.getByRole('button', { name: /drawing 3, frame 5$/ })).toBeVisible();
});

test('pick several drawings: hold them longer together, drag them together', async ({ page }) => {
	await stubTauri(page);
	await ready(page);
	const tl = page.getByRole('region', { name: 'Timeline' });
	await scribble(page, 0.3);
	for (let i = 0; i < 3; i++) await page.keyboard.press('n');
	const cel = (n: number) => tl.getByRole('button', { name: new RegExp(`drawing ${n}, frame`) });
	await expect(cel(4)).toBeVisible();
	// Ctrl+click drawings 1 and 3
	await cel(1).click({ modifiers: ['ControlOrMeta'] });
	await cel(3).click({ modifiers: ['ControlOrMeta'] });
	await expect(cel(1)).toHaveAttribute('aria-pressed', 'true');
	await expect(cel(3)).toHaveAttribute('aria-pressed', 'true');
	await expect(cel(2)).toHaveAttribute('aria-pressed', 'false');
	// F5: each picked one holds a frame longer
	await page.keyboard.press('F5');
	await expect(tl.getByRole('button', { name: /drawing 1, frame 1–2$/ })).toBeVisible();
	await expect(tl.getByRole('button', { name: /drawing 2, frame 3$/ })).toBeVisible();
	await expect(tl.getByRole('button', { name: /drawing 3, frame 4–5$/ })).toBeVisible();
	// drag drawing 3 (with 1) to the end: 2 first, then 4, then 1 and 3
	const b = (await cel(3).boundingBox())!;
	const end = (await cel(4).boundingBox())!;
	await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2);
	await page.mouse.down();
	await page.mouse.move(end.x + end.width + 30, b.y + b.height / 2, { steps: 10 });
	await expect(tl.getByTestId('drop-at')).toBeVisible();
	await page.mouse.up();
	// (numbered in order again: the two moved are now 3 and 4, still picked)
	await expect(tl.getByRole('button', { name: /drawing 1, frame 1$/ })).toBeVisible();
	await expect(tl.getByRole('button', { name: /drawing 2, frame 2$/ })).toBeVisible();
	await expect(tl.getByRole('button', { name: /drawing 3, frame 3–4$/ })).toHaveAttribute(
		'aria-pressed',
		'true'
	);
	await expect(tl.getByRole('button', { name: /drawing 4, frame 5–6$/ })).toHaveAttribute(
		'aria-pressed',
		'true'
	);
	// a new drawing changes the order: the picks end, and F5 is the drawing here's alone
	await tl.getByRole('button', { name: 'Frame 1', exact: true }).click();
	await page.keyboard.press('n');
	await expect(tl.locator('.cel[aria-pressed="true"]')).toHaveCount(0);
	await page.keyboard.press('F5');
	await expect(tl.getByRole('button', { name: /drawing 2, frame 2–3$/ })).toBeVisible();
	await expect(tl.getByRole('button', { name: /drawing 4, frame 5–6$/ })).toBeVisible();
});

test('the in and out points on the ruler: drag them to play part of the cut', async ({ page }) => {
	await stubTauri(page);
	await ready(page);
	const tl = page.getByRole('region', { name: 'Timeline' });
	await scribble(page, 0.3);
	for (let i = 0; i < 5; i++) await page.keyboard.press('n');
	const inPt = tl.getByRole('slider', { name: 'Play from (in)' });
	const outPt = tl.getByRole('slider', { name: 'Play to (out)' });
	await expect(inPt).toHaveAttribute('aria-valuenow', '1');
	await expect(outPt).toHaveAttribute('aria-valuenow', '6');
	// in to frame 2, out to frame 4
	const f2 = (await tl.getByRole('button', { name: 'Frame 2', exact: true }).boundingBox())!;
	const i0 = (await inPt.boundingBox())!;
	await page.mouse.move(i0.x + i0.width / 2, i0.y + i0.height / 2);
	await page.mouse.down();
	await page.mouse.move(f2.x + f2.width / 2, i0.y + i0.height / 2, { steps: 5 });
	await page.mouse.up();
	await expect(inPt).toHaveAttribute('aria-valuenow', '2');
	await outPt.focus();
	await page.keyboard.press('ArrowLeft');
	await page.keyboard.press('ArrowLeft');
	await expect(outPt).toHaveAttribute('aria-valuenow', '4');
	await expect(tl.getByRole('button', { name: 'Frame 4', exact: true })).toHaveClass(/ranged/);
	await expect(tl.getByRole('button', { name: 'Frame 5', exact: true })).not.toHaveClass(/ranged/);
});
