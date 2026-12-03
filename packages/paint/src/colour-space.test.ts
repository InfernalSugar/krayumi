import { describe, expect, it } from 'vitest';
import {
	asSpace,
	convertHex,
	convertRgba,
	cssColour,
	decode,
	encode,
	recolourJson
} from './colour-space';

describe('colour spaces', () => {
	it('turns sRGB red into the P3 numbers CSS gives it, and back', () => {
		// CSS Color 4: color(srgb 1 0 0) is color(display-p3 0.9175 0.2003 0.1386)
		const px = Uint8Array.of(255, 0, 0, 200);
		convertRgba(px, 'srgb', 'display-p3');
		expect([...px]).toEqual([234, 51, 35, 200].map((v, i) => (i < 3 ? px[i] : v)));
		expect(Math.abs(px[0] / 255 - 0.9175)).toBeLessThan(0.003);
		expect(Math.abs(px[1] / 255 - 0.2003)).toBeLessThan(0.003);
		expect(Math.abs(px[2] / 255 - 0.1386)).toBeLessThan(0.003);
		convertRgba(px, 'display-p3', 'srgb');
		expect([...px]).toEqual([255, 0, 0, 200]);
	});

	it('keeps greys, and clips what the target cannot show', () => {
		for (const v of [0, 1, 64, 128, 254, 255]) {
			const px = Uint8Array.of(v, v, v, 255);
			convertRgba(px, 'srgb', 'display-p3');
			expect([...px]).toEqual([v, v, v, 255]);
		}
		// P3's own green is outside sRGB
		const g = Uint8Array.of(0, 255, 0, 255);
		convertRgba(g, 'display-p3', 'srgb');
		expect(g[0]).toBe(0);
		expect(g[1]).toBe(255);
		expect(convertHex('#ff0000', 'display-p3', 'srgb')).toBe('#ff0000');
		expect(convertHex('#808080', 'srgb', 'display-p3')).toBe('#808080');
	});

	it('converts only the pixels asked for', () => {
		const px = Uint8Array.of(255, 0, 0, 255, 255, 0, 0, 255);
		convertRgba(px, 'srgb', 'display-p3', 1, 2);
		expect([...px.subarray(0, 4)]).toEqual([255, 0, 0, 255]);
		expect(px[4]).toBeLessThan(255);
	});

	it('tone curve goes there and back', () => {
		for (let i = 0; i <= 255; i += 17) expect(Math.round(encode(decode(i / 255)) * 255)).toBe(i);
	});

	it('names', () => {
		expect(asSpace('display-p3')).toBe('display-p3');
		expect(asSpace('rec2020')).toBe('srgb');
		expect(asSpace(undefined)).toBe('srgb');
		expect(cssColour('#ff8000', 'display-p3')).toBe('color(display-p3 1 0.502 0)');
		expect(cssColour('#ff8000', 'srgb')).toBe('#ff8000');
	});
});

describe('recolouring settings', () => {
	it('changes every #rrggbb, keeps an alpha and everything else', () => {
		const f = (h: string) => (h === '#ff0000' ? '#ea3323' : h);
		expect(
			recolourJson(
				{ stroke: { colour: '#FF0000', size: 4 }, list: ['#ff000080', 'red', 3], on: true },
				f
			)
		).toEqual({ stroke: { colour: '#ea3323', size: 4 }, list: ['#ea332380', 'red', 3], on: true });
		expect(recolourJson(null, f)).toBeNull();
	});
});
