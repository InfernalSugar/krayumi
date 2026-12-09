import { describe, expect, it } from 'vitest';
import { readCappedBytes, safeNext } from './util';

const req = (body: BodyInit | null) => new Request('http://x.test/', { method: 'POST', body });

describe('readCappedBytes', () => {
	it('reads a body up to the cap', async () => {
		expect(await readCappedBytes(req('hello'), 5)).toEqual(new TextEncoder().encode('hello'));
		expect(await readCappedBytes(req(null), 5)).toEqual(new Uint8Array(0));
	});
	it('gives up past the cap', async () => {
		expect(await readCappedBytes(req('hello!'), 5)).toBeNull();
	});
});

describe('safeNext', () => {
	it('keeps same-site paths only', () => {
		expect(safeNext('/account')).toBe('/account');
		expect(safeNext('//evil.test')).toBe('/progress');
	});
});
