import { expect, test } from '@playwright/test';
import { ready, stubTauri } from './helpers';

// The bug button: a report needs a title and what happened; it goes to the app's Rust side
// (which sends it to the website) with the app's details only when they're left on.

test('report a bug: checked, sent with the details, filed', async ({ page }) => {
	await stubTauri(page);
	await ready(page);
	await page.getByRole('button', { name: 'Report a bug' }).click();
	const dialog = page.getByRole('dialog', { name: 'Report a bug' });
	await expect(dialog).toBeVisible();
	await expect(dialog).toContainText('public issue');
	await dialog.getByRole('button', { name: 'Send' }).click();
	await expect(dialog.getByRole('alert')).toHaveText('Give it a short title.');
	await dialog.getByLabel('Title').fill('Undo skips a stroke');
	await dialog.getByLabel('What happened?').fill('I pressed undo and two strokes went.');
	await expect(dialog).toContainText('Krayumi 0.1.0');
	await dialog.getByRole('button', { name: 'Send' }).click();
	await expect(dialog.getByRole('status')).toContainText('filed as #7');
	const sent = await page.evaluate(
		() => (window as unknown as { __bugReport: unknown }).__bugReport
	);
	expect(sent).toMatchObject({
		report: {
			title: 'Undo skips a stroke',
			what: 'I pressed undo and two strokes went.',
			steps: '',
			app: { app: 'Krayumi Studio', version: 'Krayumi 0.1.0' }
		}
	});
	await dialog.getByRole('button', { name: 'Done' }).click();
	await expect(dialog).toBeHidden();
});

test('report a bug offline: kept to send later, no details when switched off', async ({ page }) => {
	await stubTauri(page, { bugReport: { kind: 'kept' } });
	await ready(page);
	await page.getByRole('button', { name: 'Report a bug' }).click();
	const dialog = page.getByRole('dialog', { name: 'Report a bug' });
	await dialog.getByLabel('Title').fill('Crash on export');
	await dialog.getByLabel('What happened?').fill('It closed.');
	await dialog.getByLabel('Include the app’s details').uncheck();
	await dialog.getByRole('button', { name: 'Send' }).click();
	await expect(dialog.getByRole('status')).toContainText('kept on this computer');
	const sent = await page.evaluate(
		() => (window as unknown as { __bugReport: unknown }).__bugReport
	);
	expect(sent).toMatchObject({ report: { app: {} } });
});
