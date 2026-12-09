import { describe, expect, it } from 'vitest';
import { checkTags, checkText, cleanDonateLink } from './text-check';

const code = (t: string, what: 'name' | 'description' | 'tag' = 'name') =>
	checkText(t, what)?.code ?? 'ok';

describe('ordinary brush words pass', () => {
	it.each([
		'Blood splatter',
		'Gunmetal grain',
		'Skin tones soft round',
		'Bust sketch pencil',
		'Nazca lines',
		'Mai Art inks',
		'Kai’s generated noise',
		'Sussex chalk',
		'Peacock feathers',
		'Raccoon fur',
		'Ink 2.0',
		'St. Ives watercolour',
		'Polka dot collection',
		'Love these brushes. Me too!',
		'Dry brush – 20% grain',
		'墨 Sumi ink',
		'Café crème wash',
		'Brush data: 20 settings, file: soft.myb'
	])('%s', (t) => {
		expect(code(t)).toBe('ok');
		expect(code(t, 'description')).toBe('ok');
	});
});

describe('links are refused', () => {
	it.each([
		'Get more at https://example.com',
		'http://x.y',
		'www.mybrushes',
		'mybrushes.com',
		'MyBrushes.Shop sale',
		'mail me: art@example.org',
		'discord.gg/abcd',
		'join t.me/brushes',
		'brushes (dot) com',
		'brushes [dot] net',
		'brushes dot com',
		'ｗｗｗ．example．com',
		'javascript:alert(1)',
		'data:text/html,hi',
		'mailto:x@y'
	])('%s', (t) => {
		expect(code(t, 'description')).toBe('link');
	});
	it('says the Donate button is the one link', () => {
		expect(checkText('see example.com', 'description')?.message).toMatch(/Donate button/);
	});
});

describe('banned words, however they are disguised', () => {
	it.each([
		'Sexy lines',
		'S3XY lines',
		's.e.x.y lines',
		's e x y lines',
		'SＥＸＹ lines',
		'se​xy lines',
		'nüde study',
		'n0de? no: nud3 study',
		'p o r n',
		'loli brush',
		'L0L1 brush',
		'AI generated pack',
		'AI-generated pack',
		'Made with Midjourney',
		'stable diffusion textures',
		'DALL-E grains',
		'1488',
		'rule 34'
	])('%s', (t) => {
		expect(code(t)).toBe('word');
	});
	it('names nothing of what matched', () => {
		const m = checkText('sexy', 'name')!.message;
		expect(m).not.toMatch(/sexy/i);
	});
});

describe('spam, length, emptiness, tags', () => {
	it('spam', () => {
		expect(code('Freeeeeeeeeee')).toBe('spam');
		expect(code('hahahahahahahahaha')).toBe('spam');
		expect(code('Soft ink, softer ink')).toBe('ok');
	});
	it('length', () => {
		expect(code('x'.repeat(61))).toBe('length');
		const varied = Array.from({ length: 400 }, (_, i) => `w${i}`)
			.join(' ')
			.slice(0, 1000);
		expect(code(varied, 'description')).toBe('ok');
		expect(code(varied + 'z', 'description')).toBe('length');
	});
	it('empty names when required', () => {
		expect(checkText(' ​ ', 'name', { required: true })?.code).toBe('empty');
		expect(checkText('', 'description')).toBeNull();
	});
	it('tags are tidied, deduplicated and checked', () => {
		expect(checkTags(['Ink', ' ink ', 'WATER colour', ''])).toEqual({
			tags: ['ink', 'water colour']
		});
		expect(checkTags(['ink!'])).toMatchObject({ code: 'spam' });
		expect(checkTags(['sexy'])).toMatchObject({ code: 'word' });
		expect(checkTags(Array.from({ length: 11 }, (_, i) => `t${i}`))).toMatchObject({
			code: 'length'
		});
	});
});

describe('Donate links', () => {
	it.each([
		['paypal.me/InkArtist', 'https://paypal.me/InkArtist'],
		['https://www.paypal.me/InkArtist/5', 'https://paypal.me/InkArtist/5'],
		['http://paypal.me/InkArtist/5.50EUR', 'https://paypal.me/InkArtist/5.50EUR'],
		['https://www.paypal.com/paypalme/InkArtist', 'https://paypal.me/InkArtist'],
		[
			'https://www.paypal.com/donate/?hosted_button_id=ABCD1234EFGH&utm_source=x',
			'https://www.paypal.com/donate/?hosted_button_id=ABCD1234EFGH'
		],
		[
			'https://paypal.com/donate?business=artist%40example.com&currency_code=USD',
			'https://www.paypal.com/donate/?business=artist%40example.com&currency_code=USD'
		]
	])('%s → %s', (raw, url) => {
		expect(cleanDonateLink(raw)).toEqual({ url });
	});
	it.each([
		'https://paypa1.me/InkArtist',
		'https://paypal.me.evil.com/InkArtist',
		'https://evil.com/paypal.me/InkArtist',
		'https://paypal.me@evil.com/InkArtist',
		'https://user:pass@paypal.me/InkArtist',
		'https://paypal.me:8443/InkArtist',
		'https://paypal.me/Ink/Artist/extra',
		'https://paypal.me/<script>',
		'https://www.paypal.com/signin',
		'https://www.paypal.com/donate/?hosted_button_id=bad id',
		'https://www.paypal.com/donate/',
		'javascript:alert(1)',
		'ftp://paypal.me/InkArtist',
		'paypal.me/Ink‮Artist',
		'',
		'x'.repeat(400)
	])('refuses %s', (raw) => {
		expect(cleanDonateLink(raw)).toHaveProperty('message');
	});
});
