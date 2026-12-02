import { describe, expect, it } from 'vitest';
import { choicesAt, choose, follow, newAssistant, onTrack, readAssistants } from './assistants';

const near = (a: number[], b: number[], d = 0.5) =>
	expect(Math.hypot(a[0] - b[0], a[1] - b[1])).toBeLessThan(d);

describe('assistants', () => {
	it('an ellipse: a stroke starting on it follows it round', () => {
		const e = { ...newAssistant('ellipse', 400, 400), rx: 100, ry: 50, angle: 0 };
		// (200, 200) centre: (300, 200) is on it, going down
		const c = choose(choicesAt([e], [300, 201], 8), [0, 5])!;
		expect(c).toBeTruthy();
		near(follow(c, [260, 260]), onTrack(c.track, [260, 260]));
		const q = follow(c, [200, 290]);
		near(q, [200, 250]);
		// starting far from it: nothing
		expect(choicesAt([e], [330, 200], 8)).toHaveLength(0);
	});

	it('concentric ellipses: the one through the start', () => {
		const e = { ...newAssistant('concentric', 400, 400), rx: 100, ry: 50 };
		const c = choose(choicesAt([e], [400, 200], 8), [0, 1])!;
		// twice the size: the top of it 100 above the centre
		near(follow(c, [200, 80]), [200, 100]);
	});

	it('parallel lines, an infinite ruler, a vanishing point', () => {
		const par = { ...newAssistant('parallel', 400, 400), angle: 45 };
		const c = choose(choicesAt([par], [10, 10], 8), [1, -1])!;
		// along 45° (up and right on screen) from the start
		near(follow(c, [20, 20]), [10, 10]);
		near(follow(c, [30, -10]), [30, -10]);
		const inf = { ...newAssistant('infinite', 400, 400), x: 0, y: 100, angle: 0 };
		expect(choicesAt([inf], [50, 150], 8)).toHaveLength(0);
		const r = choose(choicesAt([inf], [50, 104], 8), [1, 0])!;
		near(follow(r, [900, 130]), [900, 100]);
		const vp = { ...newAssistant('vanishing', 400, 400), x: 200, y: 0 };
		const v = choose(choicesAt([vp], [200, 300], 8), [0, -1])!;
		near(follow(v, [210, 250]), [200, 250]);
	});

	it('picks the way the stroke goes, and pulls by its strength', () => {
		const a = { ...newAssistant('parallel', 400, 400), angle: 0 };
		const b = { ...newAssistant('parallel', 400, 400), angle: 90, strength: 0.5 };
		const cs = choicesAt([a, b], [0, 0], 8);
		expect(choose(cs, [1, 9])!.dir[1]).not.toBe(0);
		near(follow(choose(cs, [1, 9])!, [10, 50]), [5, 50]);
	});

	it('reads assistants from anywhere, kept in range', () => {
		expect(
			readAssistants([
				{ kind: 'ellipse', x: 1, y: 2, rx: -5, ry: 9, angle: 400, strength: 3 },
				{ kind: 'nope' },
				'x'
			])
		).toEqual([{ kind: 'ellipse', x: 1, y: 2, rx: 1, ry: 9, angle: 40, strength: 1 }]);
		expect(readAssistants(undefined)).toEqual([]);
	});
});

describe('assistants and re-centring', () => {
	it('stay where they were put', async () => {
		const { centredGuides, defaultGuides } = await import('./guides');
		const { newAssistant } = await import('./assistants');
		const g = { ...defaultGuides(400, 300), assistants: [newAssistant('ellipse', 400, 300)] };
		g.assistants[0].x = 10;
		expect(centredGuides(g, 800, 600).assistants?.[0].x).toBe(10);
	});
});
