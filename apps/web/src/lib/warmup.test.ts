import { describe, expect, it } from 'vitest';
import type { DrillResult } from './drills';
import { ID, POOL, drillsOf, plan, resultsOf, roundsFor, summarise } from './warmup';

const DAY = 86_400_000;
const res = (id: string, at: number, avg: number): DrillResult => ({ id, at, avg, rounds: [avg] });

describe('warm-up', () => {
	it('a plan has the length’s rounds and at most four drills, taking turns', () => {
		for (const [m, n] of [
			[3, 4],
			[5, 6],
			[10, 12]
		]) {
			const p = plan({}, [], m, false, 9);
			expect(p).toHaveLength(n);
			expect(roundsFor(m)).toBe(n);
			const distinct = new Set(p);
			expect(distinct.size).toBeGreaterThanOrEqual(3);
			expect(distinct.size).toBeLessThanOrEqual(4);
			expect(p.every((id) => (POOL as readonly string[]).includes(id))).toBe(true);
		}
		expect(plan({}, [], 5, false, 9)).toEqual(plan({}, [], 5, false, 9));
		const chosen = ['ellipse-pages', 'angle-matching'];
		const p = plan({}, chosen, 5, false, 3);
		expect(p.every((id) => chosen.includes(id))).toBe(true);
		expect(p[0]).not.toBe(p[1]);
	});

	it('every drill in the pool exists', () => {
		expect(drillsOf([...POOL])).toHaveLength(POOL.length);
	});

	it('weak spots come first', () => {
		const last: Record<string, number> = Object.fromEntries(POOL.map((id) => [id, 8]));
		last['ellipse-pages'] = 3;
		last['four-corner-marks'] = 4;
		const p = plan(last, [], 3, true, 77);
		expect(p[0]).toBe('ellipse-pages');
		expect(p[1]).toBe('four-corner-marks');
	});

	it('the summary compares last week and counts the days', () => {
		const now = 100 * DAY + 3_600_000;
		const before = [
			res(ID, now - 9 * DAY, 7.0),
			res(ID, now - 10 * DAY, 7.4),
			res('ghosted-lines', now - DAY, 6),
			res('ghosted-lines', now - 2 * DAY, 6),
			res(ID, now - 25 * DAY, 5)
		];
		const s = summarise(before, 7.8, now);
		expect(s.line).toBe('Steadier than last week: 7.2 → 7.8');
		expect(s.weeks).toHaveLength(4);
		expect(s.weeks[3]).toBe(7.8);
		expect(Math.round(s.weeks[2]! * 10) / 10).toBe(7.2);
		expect(s.weeks[0]).toBe(5);
		expect(s.streak).toBe(3);
		expect(summarise([], 6.4, now).line).toMatch(/^Your first warm-up/);
		expect(summarise([res(ID, now - 8 * DAY, 7)], 6, now).line).toMatch(/^A little under/);
		// a drawing yesterday keeps the streak going too
		expect(summarise([], 6, now, [now - DAY]).streak).toBe(2);
	});

	it('results: each drill’s rounds, then the warm-up’s average', () => {
		const r = resultsOf(['ghosted-lines', 'ellipse-pages', 'ghosted-lines'], [6, 8, 7], 5);
		expect(r).toEqual([
			{ id: 'ghosted-lines', at: 5, avg: 6.5, rounds: [6, 7] },
			{ id: 'ellipse-pages', at: 5, avg: 8, rounds: [8] },
			{ id: ID, at: 5, avg: 7, rounds: [6, 8, 7] }
		]);
	});
});
