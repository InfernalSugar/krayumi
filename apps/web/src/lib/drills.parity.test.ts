/**
 * The website draws its drills with the shared crate (`crates/drills`, through the grader's
 * WebAssembly): the same targets as the native app. The fixtures are the targets the
 * website's own generators drew before they moved into the crate; both the crate
 * (`cargo test -p krayumi-drills`) and this test hold every target to them, so a change to a
 * drill shows in both, and the website can't silently draw something else.
 */
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { drills, drillById } from './drills';

const root = new URL('../../../../crates/drills/', import.meta.url);
const read = (p: string) => JSON.parse(readFileSync(new URL(p, root), 'utf8'));
/** A value's numbers, in order (an angle, or two points). */
const numbers = (v: unknown): number[] =>
	typeof v === 'number' ? [v] : Object.values(v as object).flatMap(numbers);

describe('the shared drills crate', () => {
	it('lists the website drills, each with a target', () => {
		expect(drills.map((d) => d.id)).toEqual(read('drills.json').map((d: { id: string }) => d.id));
		for (const d of drills) expect(d.target(1).prompt, d.id).toMatch(/^<svg /);
	});

	it('draws the fixtures’ targets, to the character', () => {
		const cases = read('tests/fixtures/targets.json') as {
			id: string;
			seed: number;
			w: number;
			h: number;
		}[];
		expect(cases.length).toBe(drills.length * 4);
		for (const c of cases) {
			const { id, seed, w, h, ...want } = c;
			const got = drillById(id)!.target(seed, w, h);
			const at = `${id} seed ${seed}`;
			// the pictures to the character; the dots and the angle to within rounding
			expect(Object.keys(got).sort(), at).toEqual(Object.keys(want).sort());
			for (const [k, v] of Object.entries(want)) {
				const g = (got as unknown as Record<string, unknown>)[k];
				if (typeof v === 'string') expect(g, `${at} ${k}`).toBe(v);
				else expect(numbers(g), `${at} ${k}`).toEqual(numbers(v).map((x) => expect.closeTo(x, 9)));
			}
		}
	});
});
