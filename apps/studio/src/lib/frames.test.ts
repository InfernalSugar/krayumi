import { describe, expect, it } from 'vitest';
import { joinPacket, KEEP_MOST, memoryPlan, splitPacket } from './frames';

const GB = 1 << 30;
const MB = 1 << 20;

describe('the memory limit for frames', () => {
	it('is shared: three quarters for the store, the rest for the engine’s recent drawings', () => {
		const p = memoryPlan(16 * GB, 1920, 1080);
		expect(p.store).toBe(12 * GB);
		// a 1080p drawing is ~8 MB: plenty of room, so the most
		expect(p.keep).toBe(KEEP_MOST);
		expect(p.store + p.engine).toBeLessThanOrEqual(16 * GB);
	});

	it('is never passed, even for big canvases', () => {
		for (const [limit, w, h] of [
			[1 * GB, 1920, 1080],
			[1 * GB, 3840, 2160],
			[512 * MB, 3840, 2160],
			[2 * GB, 8192, 8192]
		]) {
			const p = memoryPlan(limit, w, h);
			expect(p.store + p.engine, `${limit} ${w}×${h}`).toBeLessThanOrEqual(limit);
		}
		// 4K at 1 GB: a quarter is 256 MB, a drawing ~32 MB → 8
		expect(memoryPlan(GB, 3840, 2160).keep).toBe(8);
	});

	it('keeps no spare drawings when not even one fits (they come from the store)', () => {
		expect(memoryPlan(256 * MB, 8192, 8192).keep).toBe(0);
	});
});

describe('store packets', () => {
	/** a drawing as the engine packs it: n tiles of `bytes` each, 16-bit ones flagged */
	const packed = (n: number, deep: boolean) => {
		const tb = 64 * 64 * (deep ? 8 : 4);
		const b = new Uint8Array(4 + n * (8 + tb));
		new DataView(b.buffer).setUint32(0, (n | (deep ? 0x80000000 : 0)) >>> 0, true);
		return b;
	};
	it('split 8- and 16-bit drawings apart, as they were joined', () => {
		const a = packed(2, false);
		const b = packed(3, true);
		const parts = splitPacket(
			joinPacket([
				{ id: 7, packed: a },
				{ id: 9, packed: b }
			])
		);
		expect(parts.map((p) => p.id)).toEqual([7, 9]);
		expect(parts[0].packed.length).toBe(a.length);
		expect(parts[1].packed.length).toBe(b.length);
	});
	it('refuse a packet cut short', () => {
		const p = joinPacket([{ id: 1, packed: packed(1, true) }]);
		expect(() => splitPacket(p.subarray(0, p.length - 10))).toThrow();
	});
});
