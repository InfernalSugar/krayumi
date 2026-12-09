/**
 * Writes the shared drills crate's fixtures (crates/drills/tests/fixtures and drills.json)
 * when DUMP_DIR is set; does nothing otherwise. See crates/drills/README.md.
 */
import { writeFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { drills, seeded } from './drills';

const out = process.env.DUMP_DIR;

it.runIf(!!out)('writes the drills crate fixtures', () => {
	const meta = drills.map((d) =>
		Object.fromEntries(Object.entries(d).filter(([k]) => k !== 'target' && k !== 'generate'))
	);
	writeFileSync(`${out}/../../drills.json`, JSON.stringify(meta, null, '\t') + '\n');
	const cases: unknown[] = [];
	for (const d of drills)
		for (const [seed, w, h] of [
			[1, 800, 600],
			[7, 800, 600],
			[42, 800, 600],
			[3, 400, 300]
		])
			cases.push({ id: d.id, seed, w, h, ...d.target(seeded(seed), w, h) });
	writeFileSync(`${out}/targets.json`, JSON.stringify(cases) + '\n');
	const rng = seeded(99);
	writeFileSync(`${out}/rng.json`, JSON.stringify(Array.from({ length: 20 }, () => rng())) + '\n');
	expect(cases).toHaveLength(drills.length * 4);
});
