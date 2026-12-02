import { describe, expect, it } from 'vitest';
import { FILTERS, FILTER_GROUPS, pickFilter, reseed } from './filters';

describe('filters', () => {
	it('start with settings that show something', () => {
		for (const f of FILTERS) {
			const s = pickFilter(f.id);
			expect(s.kind).toBe(f.id);
			// every slider starts inside its range, and not all at zero
			for (const sl of f.sliders) {
				const v = s[sl.key] * sl.scale;
				expect(v).toBeGreaterThanOrEqual(sl.min);
				expect(v).toBeLessThanOrEqual(sl.max);
			}
			expect(f.sliders.some((sl) => s[sl.key] !== 0)).toBe(true);
		}
	});

	it('keep the pattern and grey switch when picking another', () => {
		const s = pickFilter('glitch', { ...pickFilter('noise'), mono: true, seed: 42 });
		expect(s).toMatchObject({ kind: 'glitch', mono: true, seed: 42, a: 0.4 });
		expect(reseed(s).seed).not.toBe(42);
	});

	it('come in their groups, in order, each once', () => {
		const ids = FILTERS.map((f) => f.id);
		expect(new Set(ids).size).toBe(ids.length);
		const order = FILTERS.map((f) => FILTER_GROUPS.indexOf(f.group));
		expect(order.every((g, i) => g >= 0 && (i === 0 || g >= order[i - 1]))).toBe(true);
	});

	it('give colour to alpha a colour as red, green and blue', () => {
		const s = pickFilter('colour-alpha');
		expect([s.b, s.c, s.d]).toEqual([1, 1, 1]);
	});

	it('move the main setting with a drag across the canvas', async () => {
		const { dragFilter, DRAG_SPAN } = await import('./filters');
		const g = pickFilter('gaussian'); // radius 8, slider 0–100
		expect(dragFilter(g, DRAG_SPAN / 2).a).toBe(58);
		expect(dragFilter(g, -DRAG_SPAN).a).toBe(0);
		expect(dragFilter(g, DRAG_SPAN * 3).a).toBe(100);
		// a percentage slider: stored 0–1
		expect(dragFilter(pickFilter('zoom'), DRAG_SPAN / 10).a).toBeCloseTo(0.3);
	});
});
