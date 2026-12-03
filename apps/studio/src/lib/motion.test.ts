import { describe, expect, it } from 'vitest';
import { STILL, isStill, motionAt, readKeys, removeKey, setKey, type Key } from './motion';

const key = (frame: number, m: Partial<Key>): Key => ({ ...STILL, frame, ease: 'linear', ...m });

describe('keyframed motion', () => {
	it('holds before the first key and after the last, mixes between', () => {
		const keys = [key(4, { x: 0, opacity: 1 }), key(14, { x: 100, opacity: 0 })];
		expect(motionAt(keys, 0).x).toBe(0);
		expect(motionAt(keys, 9)).toMatchObject({ x: 50, opacity: 0.5 });
		expect(motionAt(keys, 30)).toMatchObject({ x: 100, opacity: 0 });
		expect(isStill(motionAt([], 5))).toBe(true);
	});

	it('eases by the earlier key', () => {
		const at = (ease: Key['ease']) => motionAt([key(0, { x: 0, ease }), key(10, { x: 100 })], 5).x;
		expect(at('linear')).toBe(50);
		expect(at('in')).toBe(25);
		expect(at('out')).toBe(75);
		expect(at('inout')).toBe(50);
		expect(at('hold')).toBe(0);
		expect(motionAt([key(0, { x: 0, ease: 'inout' }), key(10, { x: 100 })], 2).x).toBeCloseTo(10.4);
	});

	it('sets, replaces and removes keys, sorted', () => {
		let keys = setKey([], key(10, { x: 1 }));
		keys = setKey(keys, key(2, { x: 2 }));
		keys = setKey(keys, key(10, { x: 3 }));
		expect(keys.map((k) => [k.frame, k.x])).toEqual([
			[2, 2],
			[10, 3]
		]);
		expect(removeKey(keys, 2).map((k) => k.frame)).toEqual([10]);
	});

	it('reads keys from anywhere, checked', () => {
		expect(
			readKeys([
				{ frame: 5, x: 3, ease: 'bounce', scale: 0 },
				{ frame: -1 },
				{ frame: 5, x: 9 },
				{ frame: 2.6, opacity: 7 },
				'x'
			])
		).toEqual([
			{ ...STILL, frame: 3, opacity: 1, ease: 'linear' },
			{ ...STILL, frame: 5, x: 3, scale: 0.01, ease: 'linear' }
		]);
	});
});
