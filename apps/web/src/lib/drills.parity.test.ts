/**
 * The website's drills and the shared Rust crate (`crates/drills`, used by the native app)
 * draw the same targets: both are checked against the same fixtures, written by these
 * generators. Change a generator here and this test says to regenerate them (see
 * crates/drills/README.md); the crate's own test then shows what to change in Rust.
 */
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { drills, drillById, seeded } from './drills';

const root = new URL('../../../../crates/drills/', import.meta.url);
const read = (p: string) => JSON.parse(readFileSync(new URL(p, root), 'utf8'));

describe('the shared drills crate', () => {
	it('has the same drill list', () => {
		const meta = drills.map((d) =>
			Object.fromEntries(Object.entries(d).filter(([k]) => k !== 'target' && k !== 'generate'))
		);
		expect(read('drills.json')).toEqual(JSON.parse(JSON.stringify(meta)));
	});

	it('was made from these targets', () => {
		const cases = read('tests/fixtures/targets.json') as {
			id: string;
			seed: number;
			w: number;
			h: number;
		}[];
		expect(cases.length).toBe(drills.length * 4);
		for (const c of cases) {
			const { id, seed, w, h, ...want } = c;
			const got = drillById(id)!.target(seeded(seed), w, h);
			expect(JSON.parse(JSON.stringify(got)), `${id} seed ${seed}`).toEqual(want);
		}
	});
});
