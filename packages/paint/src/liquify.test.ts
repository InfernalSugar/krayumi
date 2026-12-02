import { describe, expect, it } from 'vitest';
import { LIQUIFY_MODES, dabStrength, worksHeldStill } from './liquify';

describe('liquify', () => {
	it('has the eight modes, each once', () => {
		const ids = LIQUIFY_MODES.map((m) => m.id);
		expect(ids).toHaveLength(8);
		expect(new Set(ids).size).toBe(8);
	});

	it('works held still except push and edge', () => {
		expect(worksHeldStill('push')).toBe(false);
		expect(worksHeldStill('edge')).toBe(false);
		expect(worksHeldStill('twirl-left')).toBe(true);
		expect(worksHeldStill('reconstruct')).toBe(true);
	});

	it('takes pressure only when it is on, and from a pen', () => {
		expect(dabStrength(0.6, 0.2, true)).toBeCloseTo(0.18);
		expect(dabStrength(0.6, 1, true)).toBeCloseTo(0.6);
		expect(dabStrength(0.6, 0.2, false)).toBe(0.6);
		expect(dabStrength(0.6, null, true)).toBe(0.6);
	});
});
