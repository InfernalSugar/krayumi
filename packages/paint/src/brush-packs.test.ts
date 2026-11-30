import { describe, expect, it } from 'vitest';
import { addPacks, type BrushManifest } from './brushes';

const base: BrushManifest = {
	source: 's',
	license: 'l',
	categories: [
		{ id: 'animation', name: 'Animation' },
		{ id: 'studio-x', name: 'Studio X', pack: true }
	],
	brushes: [
		{ id: 'a', name: 'A', author: 'x', category: 'animation', preview: true },
		{
			id: 'studio-1',
			name: 'S1',
			author: 'K',
			category: 'studio-x',
			pack: 'studio-x',
			preview: false
		},
		{ id: 'free', name: 'Free', author: 'x', category: 'pencils', preview: true }
	],
	packs: [{ id: 'studio-x', name: 'Studio X', description: '', brushes: 1 }]
};

describe('the private brush packs, added on', () => {
	it('without them, the manifest is the app’s own', () => {
		expect(addPacks(base, null)).toBe(base);
		expect(addPacks(base, {} as never)).toBe(base);
	});

	it('their categories after the app’s, their brushes after its last pack brush, each in its folder', () => {
		const m = addPacks(base, {
			categories: [{ id: 'botanical', name: 'Botanical', pack: true }],
			brushes: [
				{
					id: 'botanical-leaf',
					name: 'Leaf',
					author: 'K',
					category: 'botanical',
					pack: 'botanical',
					preview: false,
					dir: 'packs'
				},
				{
					id: 'botanical-odd',
					name: 'Odd',
					author: 'K',
					category: 'botanical',
					pack: 'botanical',
					preview: false,
					dir: '../x'
				},
				{ id: 'free', name: 'Again', author: 'K', category: 'botanical', preview: false }
			],
			packs: [{ id: 'botanical', name: 'Botanical', description: '', brushes: 2 }]
		});
		expect(m.categories.map((c) => c.id)).toEqual(['animation', 'studio-x', 'botanical']);
		expect(m.brushes.map((b) => b.id)).toEqual([
			'a',
			'studio-1',
			'botanical-leaf',
			'botanical-odd',
			'free'
		]);
		expect(m.brushes.map((b) => b.dir)).toEqual([
			undefined,
			undefined,
			'packs',
			'packs',
			undefined
		]);
		expect(m.packs?.map((p) => p.id)).toEqual(['studio-x', 'botanical']);
	});
});
