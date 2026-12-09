import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test } from '@playwright/test';
import { E2E_BRUSH_STORE, E2E_MARKER } from '../playwright.config';
import { makeCreator, totp } from './creator';

test('the account page shows community-brush usage against the free limits', async ({ page }) => {
	await page.goto('/signup');
	const who = `e2e-${Date.now()}-${Math.random()}@example.com`;
	await page.getByLabel('Email').fill(who);
	await page.getByLabel('Password').fill('a good long password');
	await page.getByRole('button', { name: 'Create account' }).click();
	await expect(page).toHaveURL(/\/account/);
	makeCreator(who);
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
	expect(ok.headers()['content-security-policy']).toContain('sandbox');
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
	const who = `e2e-${Date.now()}-${Math.random()}@example.com`;
	await page.getByLabel('Email').fill(who);
	await page.getByLabel('Password').fill('a good long password');
	await page.getByRole('button', { name: 'Create account' }).click();
	await expect(page).toHaveURL(/\/account/);
	makeCreator(who);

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
	const who = `e2e-${Date.now()}-${Math.random()}@example.com`;
	await page.getByLabel('Email').fill(who);
	await page.getByLabel('Password').fill('a good long password');
	await page.getByRole('button', { name: 'Create account' }).click();
	await expect(page).toHaveURL(/\/account/);
	makeCreator(who);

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

// ── child-abuse material (S21-T06): only ever the harmless marker file ────────────────

async function signUp(page: import('@playwright/test').Page) {
	const email = `e2e-${Date.now()}-${Math.random()}@example.com`;
	await page.goto('/signup');
	await page.getByLabel('Email').fill(email);
	await page.getByLabel('Password').fill('a good long password');
	await page.getByRole('button', { name: 'Create account' }).click();
	await expect(page).toHaveURL(/\/account/);
	makeCreator(email);
	await page.reload();
	await page.waitForLoadState('networkidle');
	return email;
}

/** A stored zip of `files`. */
function zipOf(files: [string, Buffer][]): Buffer {
	const parts: Buffer[] = [];
	const central: Buffer[] = [];
	let at = 0;
	for (const [n, data] of files) {
		const name = Buffer.from(n);
		const local = Buffer.alloc(30);
		local.writeUInt32LE(0x04034b50, 0);
		local.writeUInt16LE(20, 4);
		local.writeUInt32LE(data.length, 18);
		local.writeUInt32LE(data.length, 22);
		local.writeUInt16LE(name.length, 26);
		const c = Buffer.alloc(46);
		c.writeUInt32LE(0x02014b50, 0);
		c.writeUInt16LE(20, 4);
		c.writeUInt16LE(20, 6);
		c.writeUInt32LE(data.length, 20);
		c.writeUInt32LE(data.length, 24);
		c.writeUInt16LE(name.length, 28);
		c.writeUInt32LE(at, 42);
		parts.push(local, name, data);
		central.push(c, name);
		at += 30 + name.length + data.length;
	}
	const cd = Buffer.concat(central);
	const end = Buffer.alloc(22);
	end.writeUInt32LE(0x06054b50, 0);
	end.writeUInt16LE(files.length, 8);
	end.writeUInt16LE(files.length, 10);
	end.writeUInt32LE(cd.length, 12);
	end.writeUInt32LE(at, 16);
	return Buffer.concat([...parts, cd, end]);
}

const upload = (page: import('@playwright/test').Page, name: string, body: Buffer) =>
	page.request.post(`/api/community/brushes/upload?name=${encodeURIComponent(name)}`, {
		data: body,
		headers: { 'content-type': 'application/octet-stream' }
	});

for (const [what, name, body] of [
	['the file itself', 'notes.png', Buffer.from(E2E_MARKER)],
	// (inside an archive the intake gate would refuse: matched all the same)
	['a file inside an archive', 'pack.brushset', zipOf([['secret.txt', Buffer.from(E2E_MARKER)]])]
] as const)
	test(`a known-abuse match (${what}): blocked, account closed, evidence kept`, async ({
		page
	}) => {
		const email = await signUp(page);
		const r = await upload(page, name, body);
		expect(r.status()).toBe(403);
		expect(await r.text()).toContain('This account has been closed.');
		// signed out for good
		await page.goto('/account');
		await expect(page).toHaveURL(/\/login/);
		await page.getByLabel('Email').fill(email);
		await page.getByLabel('Password').fill('a good long password');
		await page.getByRole('button', { name: 'Sign in' }).click();
		await expect(page.getByRole('alert')).toHaveText('This account has been closed.');
		// the upload preserved, untouched, in the locked store
		const cases = readdirSync(join(E2E_BRUSH_STORE, 'evidence', 'cases'));
		const kept = cases.map((c) =>
			readFileSync(join(E2E_BRUSH_STORE, 'evidence', 'cases', c, 'upload'))
		);
		expect(kept.some((k) => k.equals(body))).toBe(true);
	});

test('a picture the NSFW guard flags is kept back for a person, without a strike', async ({
	page
}) => {
	await signUp(page);
	// a 13 × 13 grey PNG: the stand-in guard flags that size
	const png = Buffer.from(
		'89504e470d0a1a0a0000000d494844520000000d0000000d08000000005780bba00000000f49444154789c636840060c' +
			'438407000bf8548176fae2220000000049454e44ae426082',
		'hex'
	);
	const r = await upload(page, 'tip.png', png);
	expect(r.status()).toBe(202);
	expect(await r.json()).toMatchObject({
		status: 'review',
		message: expect.stringContaining('A person')
	});
	// no strike: the next upload is fine
	expect((await upload(page, 'tip.png', png)).status()).toBe(202);
});

// ── text and links (S21-T07) ──────────────────────────────────────────────────────────

test('the Donate link takes PayPal only, rebuilt; display names follow the text rules', async ({
	page
}) => {
	await signUp(page);
	await page.waitForLoadState('networkidle');
	const link = page.getByLabel('PayPal link');
	const save = page.getByRole('button', { name: 'Save' }).nth(1);
	await link.fill('https://paypal.me.evil.com/InkArtist');
	await page.getByLabel('Code from your app').fill(totp());
	await save.click();
	await expect(page.getByRole('alert')).toContainText('PayPal.me link');
	await link.fill('www.paypal.me/InkArtist?utm=x');
	await page.getByLabel('Code from your app').fill(totp(undefined, 1));
	await save.click();
	await expect(page.getByRole('status')).toHaveText('Saved.');
	await page.goto('/account');
	await page.waitForLoadState('networkidle');
	await expect(page.getByLabel('PayPal link')).toHaveValue('https://paypal.me/InkArtist');

	await page.getByLabel('Display name').fill('S3XY brushes');
	await page.getByRole('button', { name: 'Save' }).first().click();
	await expect(page.getByRole('alert')).toContainText('a word the community rules don');
});

test('a brush name inside an upload that hides a link is refused', async ({ page }) => {
	await signUp(page);
	const myb = Buffer.from('{"version":3,"settings":{"opaque":{"base_value":1,"inputs":{}}}}');
	const r = await upload(page, 'Visit mybrushes.com.myb', myb);
	expect(r.status()).toBe(422);
	expect(await r.json()).toMatchObject({
		code: 'text',
		message: expect.stringContaining('Links aren')
	});
	expect((await upload(page, 'Soft charcoal.myb', myb)).status()).toBe(202);
});

// ── limits (S21-T08) ──────────────────────────────────────────────────────────────────

test('the daily limit: 3 new packs, then a refusal that says when the next is possible', async ({
	page
}) => {
	await signUp(page);
	const myb = (i: number) =>
		Buffer.from(`{"version":3,"settings":{"opaque":{"base_value":0.${i},"inputs":{}}}}`);
	for (let i = 1; i <= 3; i++) {
		const r = await upload(page, `Soft ${i}.myb`, myb(i));
		expect(r.status()).toBe(202);
		expect((await r.json()).usage).toMatchObject({ today: { used: i, limit: 3 } });
	}
	const r = await upload(page, 'Soft 4.myb', myb(4));
	expect(r.status()).toBe(422);
	expect(await r.json()).toMatchObject({
		code: 'quota-daily',
		message: expect.stringMatching(/3 packs in the last 24 hours.*upload again at \d{4}-\d\d-\d\d/)
	});
	await page.goto('/account');
	const usage = page.getByRole('list', { name: 'Community brush usage' });
	await expect(usage).toContainText('3 of 15 packs');
	await expect(usage).toContainText('3 of 3 new packs today');
});

test('a file with more brushes than a pack may hold is refused, not cut short', async ({
	page
}) => {
	await signUp(page);
	// a 4 × 4 grey PNG as each brush's shape
	const png = Buffer.from(
		'89504e470d0a1a0a0000000d49484452000000040000000408000000008c9ac1a20000001049444154789c633871e2c409065402007d140c81b19e71960000000049454e44ae426082',
		'hex'
	);
	const set = (n: number) =>
		zipOf(Array.from({ length: n }, (_, i) => [`B${i}/Shape.png`, png] as [string, Buffer]));
	const r = await upload(page, 'Big.brushset', set(51));
	expect(r.status()).toBe(422);
	expect(await r.json()).toMatchObject({
		code: 'quota-brushes',
		message: expect.stringContaining('more than 50 brushes')
	});
	const ok = await upload(page, 'Fifty.brushset', set(50));
	expect(ok.status()).toBe(202);
	expect((await ok.json()).brushes).toBe(50);
});
