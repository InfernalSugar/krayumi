import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test } from '@playwright/test';
import { E2E_BRUSH_STORE } from '../playwright.config';

test('the account page shows community-brush usage against the free limits', async ({ page }) => {
	await page.goto('/signup');
	await page.getByLabel('Email').fill(`e2e-${Date.now()}-${Math.random()}@example.com`);
	await page.getByLabel('Password').fill('a good long password');
	await page.getByRole('button', { name: 'Create account' }).click();
	await expect(page).toHaveURL(/\/account/);
	const usage = page.getByRole('list', { name: 'Community brush usage' });
	await expect(usage).toContainText('0 of 15 packs');
	await expect(usage).toContainText('0.0 MB of 50 MB');
});

test('published files are served by their hash, with fixed types; nothing else is', async ({
	request
}) => {
	const png = Buffer.from('not really a png, but served as one');
	const hash = createHash('sha256').update(png).digest('hex');
	const key = `blobs/${hash.slice(0, 2)}/${hash}.png`;
	mkdirSync(join(E2E_BRUSH_STORE, 'published', 'blobs', hash.slice(0, 2)), { recursive: true });
	writeFileSync(join(E2E_BRUSH_STORE, 'published', key), png);

	const ok = await request.get(`/brush-files/${key}`);
	expect(ok.status()).toBe(200);
	expect(ok.headers()['content-type']).toBe('image/png');
	expect(ok.headers()['cache-control']).toContain('immutable');
	expect(ok.headers()['x-content-type-options']).toBe('nosniff');
	expect(Buffer.from(await ok.body())).toEqual(png);

	for (const bad of [
		`blobs/${hash.slice(0, 2)}/${hash}.html`,
		'blobs/../../etc/passwd',
		'uploads/x'
	])
		expect((await request.get(`/brush-files/${bad}`)).status()).toBe(404);
});

test('uploads: sign-in needed, fakes refused with a clear message, real brushes kept privately', async ({
	page
}) => {
	const png = Buffer.from(
		'89504e470d0a1a0a0000000d4948445200000001000000010800000000' +
			'3a7e9b550000000a49444154789c63000100000500010d0a2db40000000049454e44ae426082',
		'hex'
	);
	const post = (name: string, body: Buffer) =>
		page.request.post(`/api/community/brushes/upload?name=${encodeURIComponent(name)}`, {
			data: body,
			headers: { 'content-type': 'application/octet-stream' }
		});
	expect((await post('tip.png', png)).status()).toBe(401);

	await page.goto('/signup');
	await page.getByLabel('Email').fill(`e2e-${Date.now()}-${Math.random()}@example.com`);
	await page.getByLabel('Password').fill('a good long password');
	await page.getByRole('button', { name: 'Create account' }).click();
	await expect(page).toHaveURL(/\/account/);

	const fake = await post('cool-brush.png', Buffer.concat([Buffer.from('MZ'), Buffer.alloc(500)]));
	expect(fake.status()).toBe(422);
	expect(await fake.json()).toMatchObject({
		ok: false,
		code: 'wrong-type',
		message: "This isn't a real .png file: its contents are not a brush file at all."
	});
	expect((await (await post('page.html', png)).json()).code).toBe('unknown-type');

	// a PNG whose outline is right but whose pixels are junk: through the gate, refused by
	// the converter
	const junk = Buffer.from(png);
	junk.write('zzzzzz', png.indexOf('IDAT') + 4, 'latin1');
	const broken = await post('junk.png', junk);
	expect(broken.status()).toBe(422);
	expect(await broken.json()).toMatchObject({ code: 'unreadable', message: /refused/ });

	const good = await post('tip.png', png);
	expect(good.status()).toBe(202);
	const answer = await good.json();
	expect(answer).toMatchObject({ ok: true, status: 'checking', brushes: 1, names: ['tip'] });
	const { id } = answer;
	expect(id).toMatch(/^[0-9a-f-]{36}$/);
	// kept in the private quarantine, never on the public side
	expect(existsSync(join(E2E_BRUSH_STORE, 'quarantine', 'uploads', id))).toBe(true);
	expect((await page.request.get(`/brush-files/uploads/${id}`)).status()).toBe(404);
});

test('an upload the virus scanner flags is refused, and the account gets a strike', async ({
	page
}) => {
	// the EICAR test string, hidden in a Procreate brush set (put together here, so no file
	// in the repository is one)
	const eicar = Buffer.from(
		['X5O!P%@AP[4\\PZX54(P^)7CC)7}$', 'EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*'].join('')
	);
	const name = Buffer.from('Shape.png');
	const local = Buffer.alloc(30);
	local.writeUInt32LE(0x04034b50, 0);
	local.writeUInt16LE(20, 4);
	local.writeUInt32LE(eicar.length, 18);
	local.writeUInt32LE(eicar.length, 22);
	local.writeUInt16LE(name.length, 26);
	const central = Buffer.alloc(46);
	central.writeUInt32LE(0x02014b50, 0);
	central.writeUInt16LE(20, 4);
	central.writeUInt16LE(20, 6);
	central.writeUInt32LE(eicar.length, 20);
	central.writeUInt32LE(eicar.length, 24);
	central.writeUInt16LE(name.length, 28);
	const body = Buffer.concat([local, name, eicar]);
	const cd = Buffer.concat([central, name]);
	const end = Buffer.alloc(22);
	end.writeUInt32LE(0x06054b50, 0);
	end.writeUInt16LE(1, 8);
	end.writeUInt16LE(1, 10);
	end.writeUInt32LE(cd.length, 12);
	end.writeUInt32LE(body.length, 16);
	const brushset = Buffer.concat([body, cd, end]);

	await page.goto('/signup');
	await page.getByLabel('Email').fill(`e2e-${Date.now()}-${Math.random()}@example.com`);
	await page.getByLabel('Password').fill('a good long password');
	await page.getByRole('button', { name: 'Create account' }).click();
	await expect(page).toHaveURL(/\/account/);

	const post = (n: string, b: Buffer) =>
		page.request.post(`/api/community/brushes/upload?name=${n}`, {
			data: b,
			headers: { 'content-type': 'application/octet-stream' }
		});
	const flagged = await post('pack.brushset', brushset);
	expect(flagged.status()).toBe(422);
	expect(await flagged.json()).toMatchObject({
		code: 'infected',
		message: expect.stringContaining('Eicar-Test-Signature')
	});
	// a severe strike: no uploads for 7 days
	const next = await post('pack.brushset', brushset);
	expect(next.status()).toBe(403);
	expect(await next.text()).toContain('You can upload again on');
});
