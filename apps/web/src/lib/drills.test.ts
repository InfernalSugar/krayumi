import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import {
	drillById,
	drills,
	drillsBySkill,
	loadDrillResults,
	saveDrillResult,
	DRILLS_KEY
} from './drills';
import { drillRound } from 'krayumi-grader-wasm';
import type { Stroke } from '@krayumi/paint/strokes';

const rulesToml = readFileSync(
	new URL('../../../../content/feedback/rules.toml', import.meta.url),
	'utf8'
);
const plan = readFileSync(
	new URL('../../../../docs/planning/M8_CONTENT_PLAN.md', import.meta.url),
	'utf8'
);
/** Drill ids from the plan's "New drills" table. */
const planDrills = [
	...plan
		.split('## New drills')[1]
		.split('## Rules')[0]
		.matchAll(/^\| ([a-z0-9-]+) \|/gm)
]
	.map((m) => m[1])
	.filter((id) => id !== 'id');

/**
 * Minimal XML well-formedness check for the generated SVG: every tag closes in order,
 * attributes are quoted, no stray `<` or `&`. Returns the first problem, or null.
 */
function xmlProblem(svg: string): string | null {
	const stack: string[] = [];
	const tag = /<(\/?)([a-zA-Z][\w:-]*)((?:\s+[\w:-]+="[^"<]*")*)\s*(\/?)>/y;
	let i = 0;
	while (i < svg.length) {
		const lt = svg.indexOf('<', i);
		const text = svg.slice(i, lt < 0 ? svg.length : lt);
		if (/&(?!(amp|lt|gt|quot|apos|#\d+);)/.test(text)) return `bad entity in "${text}"`;
		if (lt < 0) break;
		tag.lastIndex = lt;
		const m = tag.exec(svg);
		if (!m) return `bad tag at ${lt}: ${svg.slice(lt, lt + 60)}`;
		const [, close, name, , self] = m;
		if (close) {
			if (stack.pop() !== name) return `unexpected </${name}>`;
		} else if (!self) stack.push(name);
		i = tag.lastIndex;
	}
	return stack.length ? `unclosed <${stack.at(-1)}>` : null;
}

const ruleDrills = [
	...new Set([...rulesToml.matchAll(/^drill\s*=\s*"([^"]+)"/gm)].map((m) => m[1]))
];

describe('drill list', () => {
	it('has every drill id that rules.toml links to', () => {
		expect(ruleDrills.length).toBeGreaterThanOrEqual(13);
		for (const id of ruleDrills) expect(drillById(id), id).toBeDefined();
	});

	it('has unique ids, how-to steps and at least one round', () => {
		expect(new Set(drills.map((d) => d.id)).size).toBe(drills.length);
		for (const d of drills) {
			expect(d.howTo.length).toBeGreaterThan(0);
			expect(d.rounds).toBeGreaterThan(0);
		}
	});

	it('has the 30 drills of the M8 plan (13 original + 17 new) and the 6 anime drills', () => {
		expect(planDrills).toHaveLength(17);
		for (const id of planDrills) expect(drillById(id), id).toBeDefined();
		expect(drills).toHaveLength(36);
		const anime = drills.filter((d) => d.category === 'anime').map((d) => d.id);
		expect(anime).toEqual([
			'anime-face-turn',
			'anime-eye-shapes',
			'anime-hair-clumps',
			'anime-heads-tall',
			'anime-expressions',
			'anime-hands'
		]);
	});

	it('groups the anime drills under Anime', () => {
		const g = drillsBySkill().find((x) => x.skill === 'anime');
		expect(g?.name).toBe('Anime');
		expect(g?.drills).toHaveLength(6);
	});

	it('heads tall goes from chibi to adult', () => {
		const seen = new Set<string>();
		for (let i = 0; i < 60; i++) {
			const t = drillById('anime-heads-tall')!.target(i, 800, 600);
			seen.add(/>([\d.]+) heads</.exec(t.prompt)![1]);
		}
		expect(seen).toContain('2');
		expect(seen).toContain('8');
	});

	it('weight overrides are complete and add up to 1', () => {
		for (const d of drills) {
			if (!d.weights) continue;
			const v = Object.values(d.weights);
			expect(v, d.id).toHaveLength(8);
			expect(
				v.reduce((s, x) => s + x, 0),
				d.id
			).toBeCloseTo(1, 5);
		}
	});

	it('the creative drill is labelled and graded on a looser curve', () => {
		const creative = drills.filter((d) => d.creative).map((d) => d.id);
		expect(creative).toEqual(['exaggerate-shapes']);
		expect(drillById('exaggerate-shapes')!.curve!.pass).toBeLessThan(0.86);
	});

	it('groups every drill under a skill', () => {
		expect(drillsBySkill().flatMap((g) => g.drills)).toHaveLength(drills.length);
	});
});

describe('generators', () => {
	for (const d of drills) {
		it(`${d.id}: deterministic, valid SVG with the right viewBox`, () => {
			const a = d.generate(42);
			expect(d.generate(42)).toBe(a);
			expect(d.generate(43)).not.toBe(a);
			expect(a).toMatch(/^<svg xmlns="http:\/\/www\.w3\.org\/2000\/svg" viewBox="0 0 800 600"/);
			expect(a.endsWith('</svg>')).toBe(true);
			expect(a).not.toMatch(/NaN|undefined|Infinity/);
			expect(d.generate(7, 400, 300)).toContain('viewBox="0 0 400 300"');

			const t = d.target(42);
			for (const svg of [t.answer, t.guide].filter(Boolean) as string[]) {
				expect(svg).toMatch(/^<svg [^>]*viewBox="0 0 800 600"/);
				expect(svg).not.toMatch(/NaN|undefined|Infinity/);
			}
			// Tags balance (cheap well-formedness check).
			const open = (a.match(/<(?!\/)[a-zA-Z]+[^>]*[^/]>|<[a-zA-Z]+>/g) ?? []).length;
			const close = (a.match(/<\/[a-zA-Z]+>/g) ?? []).length;
			expect(open).toBe(close);
		});

		it(`${d.id}: well-formed and varied over many seeds`, () => {
			const seen = new Set<string>();
			for (let s = 1; s <= 25; s++) {
				const t = d.target(s * 7919);
				for (const svg of [t.prompt, t.answer, t.guide].filter(Boolean) as string[]) {
					expect(xmlProblem(svg), `${d.id} seed ${s}`).toBeNull();
					expect(svg).not.toMatch(/NaN|undefined|Infinity/);
					// ids (clip paths, masks, gradients) are namespaced: several previews share a page
					for (const m of svg.matchAll(/ id="([^"]+)"/g)) expect(m[1]).toMatch(/^pp-/);
				}
				seen.add(t.prompt);
			}
			expect(seen.size).toBe(25);
		});
	}

	const numbers = (svg: string, attr: string) =>
		[...svg.matchAll(new RegExp(` ${attr}="(-?[\\d.]+)"`, 'g'))].map((m) => +m[1]);

	it('perspective drills: the canvas guide shows the horizon and vanishing points', () => {
		for (let s = 1; s <= 20; s++) {
			const cube = drillById('cube-in-perspective')!.target(s);
			expect(cube.guide).toContain('horizon');
			expect(cube.guide!.match(/<circle/g)).toHaveLength(1);
			const box = drillById('two-point-boxes')!.target(s);
			expect(box.guide!.match(/<circle/g)).toHaveLength(2);
			// visible edges stay on the canvas
			for (const svg of [cube.answer, box.answer]) {
				for (const x of [...numbers(svg, 'x1'), ...numbers(svg, 'x2')]) {
					expect(x).toBeGreaterThanOrEqual(0);
					expect(x).toBeLessThanOrEqual(800);
				}
				for (const y of [...numbers(svg, 'y1'), ...numbers(svg, 'y2')]) {
					expect(y).toBeGreaterThanOrEqual(0);
					expect(y).toBeLessThanOrEqual(600);
				}
			}
		}
	});

	it('cube: 9 visible edges, or 7 when the vanishing point is behind a face', () => {
		for (let s = 1; s <= 30; s++) {
			const edges = drillById('cube-in-perspective')!.target(s).answer.match(/<line/g)!.length;
			expect([7, 9]).toContain(edges);
		}
	});

	const greys = (svg: string) => [...svg.matchAll(/fill="rgb\((\d+),\1,\1\)"/g)].map((m) => +m[1]);

	it('sphere: light side, halftone, reflected light, core shadow and a darker cast shadow', () => {
		for (let s = 1; s <= 10; s++) {
			const v = greys(drillById('form-shading-spheres')!.target(s).answer);
			const [cast, light, half, reflect, core] = v;
			expect(new Set(v).size).toBe(5);
			expect(light).toBeGreaterThan(half);
			expect(half).toBeGreaterThan(reflect);
			expect(reflect).toBeGreaterThan(core);
			expect(cast).toBeLessThan(core);
		}
	});

	it('cast shadow: the shadow is darker than every face', () => {
		for (let s = 1; s <= 10; s++) {
			const [shadow, ...faces] = greys(drillById('cast-shadow-blocks')!.target(s).answer);
			expect(faces.length).toBeGreaterThanOrEqual(2);
			for (const f of faces) expect(f).toBeGreaterThan(shadow);
		}
	});

	it('atmospheric layers: four layers, each nearer one darker', () => {
		for (let s = 1; s <= 10; s++) {
			const v = greys(drillById('atmospheric-layers')!.target(s).answer);
			expect(v).toHaveLength(4);
			for (let i = 1; i < 4; i++) expect(v[i]).toBeLessThan(v[i - 1]);
		}
	});

	it('hatching: each patch has more ink than the one before', () => {
		for (let s = 1; s <= 10; s++) {
			const t = drillById('hatching-patches')!.target(s);
			const boxes = [...t.guide!.matchAll(/<rect x="([\d.]+)" y="[\d.]+" width="([\d.]+)"/g)].map(
				(m) => [+m[1], +m[1] + +m[2]]
			);
			const segments = [
				...t.answer.matchAll(/<line x1="([\d.]+)" y1="([\d.]+)" x2="([\d.]+)" y2="([\d.]+)"/g)
			].map((m) => m.slice(1).map(Number));
			const ink = boxes.map(([x0, x1]) =>
				segments
					.filter(([ax, , bx]) => (ax + bx) / 2 >= x0 && (ax + bx) / 2 <= x1)
					.reduce((sum, [ax, ay, bx, by]) => sum + Math.hypot(bx - ax, by - ay), 0)
			);
			expect(ink.length).toBeGreaterThanOrEqual(4);
			for (let i = 1; i < ink.length; i++) expect(ink[i]).toBeGreaterThan(ink[i - 1]);
		}
	});

	it('line weight: the target has a thick end and a thin end on the canvas', () => {
		for (let s = 0; s < 30; s++) {
			const { taper } = drillById('line-weight-pressure')!.target(s);
			for (const p of [taper!.a, taper!.b]) {
				expect(p.x).toBeGreaterThan(0);
				expect(p.x).toBeLessThan(800);
				expect(p.y).toBeGreaterThan(0);
				expect(p.y).toBeLessThan(600);
			}
			expect(Math.hypot(taper!.b.x - taper!.a.x, taper!.b.y - taper!.a.y)).toBeGreaterThan(300);
		}
	});

	it('eye placement: the canvas guide has the head, the answer only the eyes', () => {
		const t = drillById('eye-placement')!.target(5);
		expect(t.guide).toMatch(/<path d="M[^"]+A/); // head arc
		expect(t.answer).not.toMatch(/ A\d/);
		expect(t.prompt.length).toBeGreaterThan(t.answer.length);
	});

	it('ghosted-lines dots stay on the canvas', () => {
		for (let s = 0; s < 50; s++) {
			const { segment } = drillById('ghosted-lines')!.target(s);
			for (const p of [segment!.a, segment!.b]) {
				expect(p.x).toBeGreaterThan(0);
				expect(p.x).toBeLessThan(800);
				expect(p.y).toBeGreaterThan(0);
				expect(p.y).toBeLessThan(600);
			}
		}
	});
});

// The line maths themselves are tested in the shared crate (crates/drills/tests/
// line_maths.rs): here, that the website reaches them and gets the result it expects.
const stroke = (pts: [number, number][]): Stroke => ({
	brushId: 'pen',
	eraser: false,
	points: pts.map(([x, y], i) => ({ x, y, pressure: 0.5, t: i * 8 }))
});
const along = (a: [number, number], b: [number, number], wobble = 0): [number, number][] =>
	Array.from({ length: 41 }, (_, i) => [
		a[0] + ((b[0] - a[0]) * i) / 40,
		a[1] + ((b[1] - a[1]) * i) / 40 + Math.sin(i / 3) * wobble
	]);

/** A grey 800 × 600 picture with the points inked. */
function inked(pts: [number, number][]) {
	const g = new Uint8Array(800 * 600).fill(255);
	for (const [x, y] of pts)
		for (let dy = -2; dy <= 2; dy++)
			for (let dx = -2; dx <= 2; dx++) g[(Math.round(y) + dy) * 800 + Math.round(x) + dx] = 20;
	return g;
}

describe('scoring through the shared crate', () => {
	it('ghosted lines: straight on the dots beats wobbly, with the line measures', () => {
		const t = drillById('ghosted-lines')!.target(3);
		const { a, b } = t.segment!;
		const round = (wobble: number) => {
			const pts = along([a.x, a.y], [b.x, b.y], wobble);
			return drillRound(
				'ghosted-lines',
				800,
				600,
				inked(pts),
				inked(along([a.x, a.y], [b.x, b.y])),
				[stroke(pts)],
				t
			) as {
				score: number;
				line: { straightness: number; endpointError?: number; score: number } | null;
			};
		};
		const good = round(0);
		const bad = round(25);
		expect(good.line!.endpointError).toBeCloseTo(0, 2);
		expect(good.line!.score).toBeCloseTo(1, 2);
		expect(bad.line!.straightness).toBeGreaterThan(0.02);
		expect(good.score).toBeGreaterThan(bad.score);
		expect(good.score).toBeLessThanOrEqual(10);
	});

	it('a blank drawing scores 1 with no measures', () => {
		const t = drillById('angle-matching')!.target(1);
		const r = drillRound(
			'angle-matching',
			800,
			600,
			new Uint8Array(800 * 600).fill(255),
			new Uint8Array(800 * 600).fill(255),
			[],
			t
		) as {
			score: number;
			line: unknown;
		};
		expect(r.score).toBe(1);
		expect(r.line).toBeNull();
	});
});

describe('drill results storage', () => {
	const mem = () => {
		const m = new Map<string, string>();
		return {
			getItem: (k: string) => m.get(k) ?? null,
			setItem: (k: string, v: string) => void m.set(k, v)
		};
	};

	it('appends results and keeps the last 200', () => {
		const s = mem();
		for (let i = 0; i < 205; i++)
			saveDrillResult({ id: 'ghosted-lines', at: i, avg: 5, rounds: [5] }, s);
		const list = loadDrillResults(s);
		expect(list).toHaveLength(200);
		expect(list[0].at).toBe(5);
		expect(JSON.parse(s.getItem(DRILLS_KEY)!)[199]).toEqual({
			id: 'ghosted-lines',
			at: 204,
			avg: 5,
			rounds: [5]
		});
	});
});
