import Database from 'better-sqlite3';
import { createHash, randomBytes } from 'node:crypto';
import { expect, test, type Browser, type Page } from '@playwright/test';
import { E2E_ADMIN, E2E_DB, E2E_PACK_KEY } from '../playwright.config';
import { makeCreator, totp } from './creator';

// Community brushes from upload to the page (S21-T09): a new account's pack waits for the
// owner, who approves it from blurred previews; reports hide a pack; the owner restores it.

async function signUp(page: Page, email = `e2e-${Date.now()}-${Math.random()}@example.com`) {
	await page.goto('/signup');
	await page.getByLabel('Email').fill(email);
	await page.getByLabel('Password').fill('a good long password');
	await page.getByRole('button', { name: 'Create account' }).click();
	await expect(page).toHaveURL(/\/account/);
	await page.waitForLoadState('networkidle');
	makeCreator(email);
	await page.reload();
	await page.waitForLoadState('networkidle');
	return email;
}

/** The owner: a Google-only account with the listed email, made and signed in straight in
 * the database (no Google in e2e; and no sign-up, which counts against the site's limit on
 * sign-ins from one address). */
async function owner(browser: Browser) {
	const db = new Database(E2E_DB);
	const user = db.prepare('SELECT id FROM users WHERE email = ?').get(E2E_ADMIN) as
		{ id: string } | undefined;
	const id = user?.id ?? `u_e2eowner${Date.now()}`;
	if (!user)
		db.prepare(
			"INSERT INTO users (id, email, name, google_id, created_at, email_verified_at) VALUES (?, ?, 'Owner', 'e2e-google', ?, ?)"
		).run(id, E2E_ADMIN, Date.now(), Date.now());
	const token = randomBytes(20).toString('hex');
	db.prepare('INSERT INTO sessions (id, user_id, expires_at) VALUES (?, ?, ?)').run(
		createHash('sha256').update(token).digest('hex'),
		id,
		Date.now() + 86_400_000
	);
	db.close();
	const context = await browser.newContext();
	await context.addCookies([{ name: 'pp_session', value: token, url: 'http://localhost:4173' }]);
	return context.newPage();
}

const png4 = Buffer.from(
	'89504e470d0a1a0a0000000d49484452000000040000000408000000008c9ac1a20000001049444154789c633871e2c409065402007d140c81b19e71960000000049454e44ae426082',
	'hex'
);

test('upload → held for review → approved from blurred previews → shown → reported → restored', async ({
	page,
	browser
}) => {
	// a creator with a Donate link
	await signUp(page);
	await page.getByLabel('Display name').fill('Ink Artist');
	await page.getByRole('button', { name: 'Save' }).first().click();
	await expect(page.getByRole('status')).toHaveText('Saved.');
	await page.getByLabel('PayPal link').fill('paypal.me/InkArtist');
	await page.getByLabel('Code from your app').fill(totp());
	await page.getByRole('button', { name: 'Save' }).nth(1).click();

	// the upload page: the file's checks, then its details
	await page.goto('/brushes/upload');
	await page.waitForLoadState('networkidle');
	await expect(page.getByRole('list', { name: 'Your brush space' })).toContainText('0 of 15 packs');
	await page.getByLabel('Brush file').setInputFiles({
		name: 'Dry tip.png',
		mimeType: 'image/png',
		buffer: png4
	});
	await page.getByRole('button', { name: 'Check my file' }).click();
	await expect(page.getByRole('status')).toContainText('1 brush found');
	await page.getByLabel('Pack name').fill('Dry tips');
	await page.getByLabel(/Description/).fill('A dry little tip.');
	await page.getByLabel(/Tags/).fill('dry, Texture');
	await page.getByLabel('Personal and commercial use').check();
	await page.getByRole('button', { name: 'Share this pack' }).click();
	await expect(page.getByRole('status')).toContainText('A person will look at your pack');

	// not on the brushes page yet
	await page.goto('/brushes');
	await expect(page.getByText('Dry tips')).toHaveCount(0);

	// nobody but the owner sees the review screen
	expect((await page.goto('/admin/brushes'))?.status()).toBe(404);
	const boss = await owner(browser);
	await boss.goto('/admin/brushes');
	const item = boss.getByRole('region', { name: 'Upload Dry tips' });
	await expect(item).toContainText('A new account’s first packs');
	await expect(item.getByRole('img', { name: /Blurred preview/ }).first()).toBeVisible();
	// the previews are small blurred JPEGs made on the server, not the picture itself
	const src = await item.getByRole('img').first().getAttribute('src');
	expect(src).toMatch(/^data:image\/jpeg;base64,/);
	await item.getByRole('button', { name: 'Approve and publish' }).click();
	await expect(boss.getByRole('status')).toHaveText('Published.');

	// shown, with its licence, its brush's stroke and Donate button
	await page.goto('/brushes');
	await page.getByRole('link', { name: /Dry tips/ }).click();
	await expect(page.getByRole('heading', { name: 'Dry tips' })).toBeVisible();
	await expect(page.getByText('by Ink Artist')).toBeVisible();
	await expect(page.getByText('dry · texture')).toBeVisible();
	await expect(page.getByRole('heading', { name: 'Personal and commercial use' })).toBeVisible();
	const stroke = page.getByRole('list', { name: 'Brushes in this pack' }).locator('img');
	await expect(stroke).toHaveCount(1);
	// a stroke drawn with the brush by the app's engine, as the app's picker shows it (#757);
	// the picture really loads
	await expect(stroke).toHaveAttribute('alt', 'A stroke drawn with Dry tip');
	await expect.poll(() => stroke.evaluate((i: HTMLImageElement) => i.naturalWidth)).toBe(112);
	const donate = page.getByRole('link', { name: 'Donate to Ink Artist' });
	await expect(donate).toHaveAttribute('href', 'https://paypal.me/InkArtist');
	await expect(donate).toHaveAttribute('rel', /noopener/);
	const packUrl = page.url();

	// someone reports it as child abuse: hidden at once
	const other = await (await browser.newContext()).newPage();
	await signUp(other);
	await other.goto(packUrl);
	await other.getByLabel('What’s wrong?').selectOption('csam');
	await other.getByRole('button', { name: 'Report this pack' }).click();
	await expect(other.getByRole('status')).toContainText('your report is in');
	expect((await other.goto(packUrl))?.status()).toBe(404);
	await page.goto(packUrl); // its creator still sees it
	await expect(page.getByText('hidden while it’s reviewed')).toBeVisible();

	// the owner finds nothing wrong: shown again
	await boss.goto('/admin/brushes');
	const reported = boss.getByRole('region', { name: 'Reported Dry tips' });
	await expect(reported).toContainText('1 report (csam) · hidden');
	await reported.getByRole('button', { name: 'Nothing wrong: show it' }).click();
	await expect(boss.getByRole('status')).toHaveText('Restored.');
	expect((await other.goto(packUrl))?.status()).toBe(200);

	// then it turns out to be stolen: taken down, and the log has it (S21-T13)
	await boss.goto(packUrl);
	await boss.getByLabel('What’s wrong?').selectOption('stolen');
	await boss.getByRole('button', { name: 'Report this pack' }).click();
	await expect(boss.getByRole('status')).toContainText('your report is in');
	await boss.goto('/admin/brushes');
	const again = boss.getByRole('region', { name: 'Reported Dry tips' });
	await again.getByLabel('Rule broken').selectOption('stolen');
	await again.getByRole('button', { name: 'Take it down' }).click();
	await expect(boss.getByRole('status')).toHaveText('Taken down.');
	const log = boss.getByRole('table', { name: 'Moderation log' });
	await expect(log).toContainText(`owner:${E2E_ADMIN}takedown`);
	await expect(log).toContainText('strike');
	await expect(log).toContainText('restore');
	await expect(log).toContainText('approve');
	await expect(log).toContainText('reportshide');
	expect((await other.goto(packUrl))?.status()).toBe(404);
});

test('a burst of uploads from one account raises an alarm the owner sees', async ({
	page,
	browser
}) => {
	const email = await signUp(page);
	for (let i = 0; i < 6; i++) {
		const r = await page.request.post(`/api/community/brushes/upload?name=junk${i}.exe`, {
			data: Buffer.from('MZ'),
			headers: { 'content-type': 'application/octet-stream' }
		});
		expect(r.status()).toBe(422);
	}
	const boss = await owner(browser);
	await boss.goto('/admin/brushes');
	await expect(boss.getByRole('list', { name: 'Busiest accounts' })).toContainText(
		`${email}: 6 tries`
	);
	await expect(boss.getByRole('table', { name: 'Moderation log' })).toContainText(
		`One account (${email}) tried 6 brush uploads in the last hour`
	);
});

test('favourites follow the account, and a linked app gets them with its own token', async ({
	page,
	browser,
	request
}) => {
	// a published pack (a new account's first: the owner approves it)
	await signUp(page);
	await page.goto('/brushes/upload');
	await page.waitForLoadState('networkidle');
	await page
		.getByLabel('Brush file')
		.setInputFiles({ name: 'Grain.png', mimeType: 'image/png', buffer: png4 });
	await page.getByRole('button', { name: 'Check my file' }).click();
	await expect(page.getByRole('status')).toContainText('1 brush found');
	await page.getByLabel('Pack name').fill('Grain pack');
	await page.getByLabel('Free for anything (CC0)').check();
	await page.getByRole('button', { name: 'Share this pack' }).click();
	await expect(page.getByRole('status')).toContainText('A person will look');
	const boss = await owner(browser);
	await boss.goto('/admin/brushes');
	await boss
		.getByRole('region', { name: 'Upload Grain pack' })
		.getByRole('button', { name: 'Approve and publish' })
		.click();
	await expect(boss.getByRole('status')).toHaveText('Published.');

	// someone else favourites it
	const fan = await (await browser.newContext()).newPage();
	await signUp(fan);
	await fan.goto('/brushes');
	await fan.getByRole('link', { name: /Grain pack/ }).click();
	await fan.waitForLoadState('networkidle');
	await fan.getByRole('button', { name: '☆ Add to my library' }).click();
	await expect(fan.getByRole('button', { name: '★ In your library' })).toBeVisible();
	await fan.goto('/brushes/library');
	await expect(fan.getByRole('list', { name: 'Favourites' })).toContainText('Grain pack');

	// the desktop app links: a code, approved on the website, then its own token
	const start = await request.post('/api/app/link', { data: { name: 'Krayumi on the test PC' } });
	const { code, poll, url } = await start.json();
	expect((await (await request.post('/api/app/link/poll', { data: { poll } })).json()).state).toBe(
		'pending'
	);
	await fan.goto(url);
	await expect(fan.getByText('Krayumi on the test PC')).toBeVisible();
	await expect(fan.getByText(code)).toBeVisible();
	await fan.getByRole('button', { name: 'Link this app' }).click();
	await expect(fan.getByRole('status')).toContainText('Linked');
	const linked = await (await request.post('/api/app/link/poll', { data: { poll } })).json();
	expect(linked.state).toBe('linked');
	const auth = { authorization: `Bearer ${linked.token}` };

	// the app's library: the favourite, with files named by their SHA-256
	const lib = await (await request.get('/api/community/brushes/library', { headers: auth })).json();
	expect(lib.favourites.map((p: { name: string }) => p.name)).toEqual(['Grain pack']);
	const file = lib.favourites[0].files.find((f: { path: string }) => f.path === 'pack.json');
	expect(file.sha256).toMatch(/^[0-9a-f]{64}$/);
	// signed by the site over its listing, as the app checks it (S21-T12)
	const pack = lib.favourites[0];
	const { createPublicKey, verify } = await import('node:crypto');
	const lines = [...pack.files]
		.sort((a: { path: string }, b: { path: string }) => (a.path < b.path ? -1 : 1))
		.map(
			(f: { path: string; sha256: string; bytes: number }) => `${f.path} ${f.sha256} ${f.bytes}`
		);
	const message = ['krayumi-pack-v1', pack.id, ...lines].join('\n') + '\n';
	const key = createPublicKey({
		key: Buffer.concat([
			Buffer.from('302a300506032b6570032100', 'hex'),
			Buffer.from(E2E_PACK_KEY, 'base64')
		]),
		format: 'der',
		type: 'spki'
	});
	expect(verify(null, Buffer.from(message), key, Buffer.from(pack.signature, 'base64'))).toBe(true);
	const got = await request.get(file.url);
	expect(got.status()).toBe(200);
	const { createHash } = await import('node:crypto');
	expect(
		createHash('sha256')
			.update(await got.body())
			.digest('hex')
	).toBe(file.sha256);

	// an app can unlink itself: its token stops working at once
	const start2 = await (
		await request.post('/api/app/link', { data: { name: 'Second app' } })
	).json();
	await fan.goto(start2.url);
	await fan.getByRole('button', { name: 'Link this app' }).click();
	await expect(fan.getByRole('status')).toContainText('Linked');
	const second = await (
		await request.post('/api/app/link/poll', { data: { poll: start2.poll } })
	).json();
	const auth2 = { authorization: `Bearer ${second.token}` };
	expect((await request.get('/api/community/brushes/library', { headers: auth2 })).status()).toBe(
		200
	);
	expect(
		await (await request.post('/api/app/unlink', { headers: auth2, data: {} })).json()
	).toEqual({
		ok: true
	});
	expect((await request.get('/api/community/brushes/library', { headers: auth2 })).status()).toBe(
		401
	);

	// unlinked on the account page: the token stops working
	await fan.goto('/account');
	await fan.waitForLoadState('networkidle');
	await expect(fan.getByRole('list', { name: 'Linked apps' })).toContainText(
		'Krayumi on the test PC'
	);
	await fan.getByRole('button', { name: 'Unlink' }).click();
	await expect(fan.getByRole('list', { name: 'Linked apps' })).toHaveCount(0);
	expect((await request.get('/api/community/brushes/library', { headers: auth })).status()).toBe(
		401
	);
	// its creator removes it (S21-T11): gone for everyone; the fan's library says why
	await page.goto('/brushes/library');
	await page.getByRole('link', { name: 'Grain pack' }).click();
	await page.waitForLoadState('networkidle');
	const packUrl = page.url();
	await page.getByRole('button', { name: 'Remove this pack' }).click();
	await expect(page.getByRole('alert')).toHaveText('Tick the box to confirm.');
	await page.getByLabel('Yes, remove it for everyone').check();
	await page.getByRole('button', { name: 'Remove this pack' }).click();
	await expect(page.getByRole('status')).toHaveText('Your pack is removed.');
	expect((await fan.goto(packUrl))?.status()).toBe(404);
	const fanLib = await (await fan.request.get('/api/community/brushes/library')).json();
	expect(fanLib.favourites).toEqual([]);
	expect(fanLib.removed).toMatchObject([{ name: 'Grain pack', removedBy: 'creator' }]);
	// and its file is gone from storage
	await expect.poll(async () => (await request.get(file.url)).status()).toBe(404);
});
