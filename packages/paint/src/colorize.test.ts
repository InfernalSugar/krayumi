import { describe, expect, it, vi } from 'vitest';

vi.mock('krayumi-brush-wasm', () => ({ colorize: vi.fn(), carryHints: vi.fn() }));
const { mixHints, BACKGROUND_HINT } = await import('./colorize');

describe('colorize', () => {
	it('lays carried hints over the ones there, and leaves the rest', () => {
		const base = new Uint8Array([1, 2, 3, 255, 9, 9, 9, 255]);
		const carried = new Uint8Array([0, 0, 0, 0, 200, 10, 10, 255]);
		expect([...mixHints(base, carried)]).toEqual([1, 2, 3, 255, 200, 10, 10, 255]);
		expect([...base]).toEqual([1, 2, 3, 255, 9, 9, 9, 255]);
	});

	it('keeps the background hint the engine knows', () => {
		expect(BACKGROUND_HINT).toBe('#ff00ff');
	});
});
