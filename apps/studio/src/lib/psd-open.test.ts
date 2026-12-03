import { describe, expect, it } from 'vitest';
import { psdStem, psdToDoc, tooBig } from './psd-open';

describe('opening a Photoshop file', () => {
	it('make its layers and groups a project, the top layer active', () => {
		const px = (v: number) => new Uint8Array(2 * 2 * 4).fill(v);
		const doc = psdToDoc(
			{
				width: 2,
				height: 2,
				groups: [{ name: 'Hero', opacity: 0.5, visible: true }],
				layers: [
					{
						name: 'Paper',
						rgba: px(255),
						opacity: 1,
						blend: 'normal',
						visible: true,
						clip: true,
						group: 0
					},
					{
						name: 'Line',
						rgba: px(9),
						opacity: 0.8,
						blend: 'multiply',
						visible: false,
						clip: true,
						group: 1,
						mask: new Uint8Array(4).fill(255)
					}
				],
				notes: []
			},
			24
		);
		expect(doc.groups).toEqual([{ id: 1, name: 'Hero', opacity: 0.5, visible: true }]);
		expect(doc.layers.map((l) => [l.id, l.name, l.group, l.clip, l.blend, l.visible])).toEqual([
			[1, 'Paper', 0, false, 'normal', true],
			[2, 'Line', 1, true, 'multiply', false]
		]);
		expect(doc.layers[1].mask).toHaveLength(4);
		expect(doc.layers[0].mask).toBeUndefined();
		expect(doc.activeLayer).toBe(2);
		expect([doc.width, doc.height, doc.fps]).toEqual([2, 2, 24]);
	});

	it('give a file with nothing to keep an empty layer', () => {
		const doc = psdToDoc({ width: 3, height: 1, groups: [], layers: [], notes: [] }, 12);
		expect(doc.layers).toHaveLength(1);
		expect(doc.layers[0].rgba).toHaveLength(12);
	});

	it('open a file with a Display P3 profile as a P3 project', () => {
		const base = { width: 3, height: 1, groups: [], layers: [], notes: [] };
		expect(psdToDoc({ ...base, space: 'display-p3' }, 12).space).toBe('display-p3');
		expect(psdToDoc({ ...base, space: 'srgb' }, 12)).not.toHaveProperty('space');
		expect(psdToDoc(base, 12)).not.toHaveProperty('space');
	});

	it('refuse pictures bigger than a canvas can be', () => {
		expect(tooBig(4000, 3000)).toBe('');
		expect(tooBig(9000, 100)).toMatch(/9000 × 100 px/);
		expect(tooBig(8000, 8000)).not.toBe('');
	});

	it('name the project after the file', () => {
		expect(psdStem('Hero sheet.PSD')).toBe('Hero sheet');
		expect(psdStem('big.psb')).toBe('big');
	});
});

describe('Krita files', () => {
	it('read the app’s answer: the header, then each layer’s pixels', async () => {
		const { readLayeredAnswer, readCommand, psdStem } = await import('./psd-open');
		const head = JSON.stringify({
			width: 2,
			height: 1,
			layers: [
				{ name: 'A', opacity: 1, blend: 'normal', visible: true, clip: false, group: 0 },
				{ name: 'B', opacity: 0.5, blend: 'multiply', visible: false, clip: false, group: 1 }
			],
			groups: [{ name: 'G', opacity: 1, visible: true }],
			notes: ['n']
		});
		const h = new TextEncoder().encode(head);
		const buf = new Uint8Array(4 + h.length + 16);
		new DataView(buf.buffer).setUint32(0, h.length, true);
		buf.set(h, 4);
		buf.set([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16], 4 + h.length);
		const r = readLayeredAnswer(buf.buffer);
		expect(r.layers.map((l) => [l.name, [...l.rgba]])).toEqual([
			['A', [1, 2, 3, 4, 5, 6, 7, 8]],
			['B', [9, 10, 11, 12, 13, 14, 15, 16]]
		]);
		expect(r.layers[1]).toMatchObject({ blend: 'multiply', visible: false, group: 1 });
		expect(r.notes).toEqual(['n']);
		expect(readCommand('Sketch.KRA')).toBe('read_kra');
		expect(readCommand('Hero.procreate')).toBe('read_procreate');
		expect(readCommand('Hero.psb')).toBe('read_psd');
		expect(psdStem('Sketch.kra')).toBe('Sketch');
		expect(psdStem('Hero.Procreate')).toBe('Hero');
	});

	it('read a layer’s mask after its pixels, and refuse an answer cut short', async () => {
		const { readLayeredAnswer } = await import('./psd-open');
		const head = new TextEncoder().encode(
			JSON.stringify({
				width: 2,
				height: 1,
				layers: [
					{
						name: 'M',
						opacity: 1,
						blend: 'normal',
						visible: true,
						clip: true,
						group: 0,
						mask: true
					},
					{
						name: 'N',
						opacity: 1,
						blend: 'normal',
						visible: true,
						clip: false,
						group: 0,
						mask: false
					}
				],
				groups: [],
				notes: []
			})
		);
		const buf = new Uint8Array(4 + head.length + 8 + 2 + 8);
		new DataView(buf.buffer).setUint32(0, head.length, true);
		buf.set(head, 4);
		buf.set([1, 2, 3, 4, 5, 6, 7, 8, 255, 0, 9, 9, 9, 9, 9, 9, 9, 9], 4 + head.length);
		const r = readLayeredAnswer(buf.buffer);
		expect([...r.layers[0].rgba]).toEqual([1, 2, 3, 4, 5, 6, 7, 8]);
		expect([...r.layers[0].mask!]).toEqual([255, 0]);
		expect(r.layers[0].clip).toBe(true);
		expect(r.layers[1].mask).toBeUndefined();
		expect([...r.layers[1].rgba]).toEqual([9, 9, 9, 9, 9, 9, 9, 9]);
		expect('mask' in r.layers[1]).toBe(false);
		expect(() => readLayeredAnswer(buf.slice(0, buf.length - 1).buffer)).toThrow(/cut short/);
	});

	it('bring a layer’s effects in as its style, checked', async () => {
		const { psdToDoc } = await import('./psd-open');
		const rgba = new Uint8Array(4);
		const base = { opacity: 1, blend: 'normal', visible: true, clip: false, group: 0, rgba };
		const doc = psdToDoc(
			{
				width: 1,
				height: 1,
				groups: [],
				notes: [],
				layers: [
					{ ...base, name: 'Plain' },
					{
						...base,
						name: 'Shadowed',
						style: { shadow: { on: true, colour: '#ff0000', distance: 900 } }
					},
					{ ...base, name: 'Junk', style: 'not a style' }
				]
			},
			24
		);
		expect(doc.layers[0].style).toBeUndefined();
		expect(doc.layers[1].style?.shadow).toMatchObject({
			on: true,
			colour: '#ff0000',
			distance: 200
		});
		expect(doc.layers[2].style).toBeUndefined();
	});
});
