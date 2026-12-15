/**
 * Fundamentals drills (M6-T02): short, scored practice exercises.
 *
 * One source for both apps (#626): the list is the shared crate's `crates/drills/drills.json`,
 * and every target is drawn by `crates/drills` through WebAssembly (the grader's package), the
 * same code the native app runs, so a seed gives the same target in both and a round scores
 * the same (`drill-grade.ts`). Targets are seeded procedural geometry: endless, licence-free
 * practice, and deterministic tests. Nothing is learned from data (see
 * docs/planning/CONTENT_GUIDE.md → Drills).
 */
import init, { drillTarget } from 'krayumi-grader-wasm';
import { queueSync } from './sync';
import type { GradeWeights, ScoreCurve } from './grader';
import list from '../../../../crates/drills/drills.json';

/** A point on the canvas, in pixels. */
export interface Pt {
	x: number;
	y: number;
}

export type DrillKind =
	'lines' | 'ellipses' | 'boxes' | 'shapes' | 'values' | 'figure' | 'reference';

/** Same skill ids as `content/feedback/rules.toml`. */
export type DrillSkill =
	'line_confidence' | 'proportions' | 'placement' | 'outline' | 'silhouette' | 'tone';

/** One round's target. */
export interface DrillTarget {
	/** What the student sees in the target tile. */
	prompt: string;
	/** What their drawing is graded against (often the same picture as `prompt`). */
	answer: string;
	/** Optional marks shown faintly *over* the canvas (never part of the graded ink). */
	guide?: string;
	/** ghosted-lines: the two dots to join, canvas pixels. */
	segment?: { a: Pt; b: Pt };
	/** angle-matching: the line's angle, degrees in [0, 180). */
	angle?: number;
	/** line-weight-pressure: the thick end `a` and the thin end `b`, canvas pixels. */
	taper?: { a: Pt; b: Pt };
}

export interface Drill {
	id: string;
	name: string;
	skill: DrillSkill;
	blurb: string;
	howTo: string[];
	rounds: number;
	/** Countdown per round; without it the timer counts up. */
	secondsPerRound?: number;
	kind: DrillKind;
	/** Brush the canvas starts with. */
	brush: DrillBrush;
	/** Grader weight overrides (missing fields use the fundamentals defaults). */
	weights?: Partial<GradeWeights>;
	/** Score curve override, for loosely graded drills (missing fields use the grader default). */
	curve?: Partial<ScoreCurve>;
	/** Draw "blind": canvas ink is hidden until the round ends; scored on line confidence only. */
	blind?: boolean;
	/** A creative exercise: there is no single right answer, so it is graded loosely. */
	creative?: boolean;
	/**
	 * The target for a seed (the same seed, the same target, in both apps). Reference drills
	 * use it as the fallback when no picture loads. Needs `drillsReady()` first.
	 */
	target: (seed: number, w?: number, h?: number) => DrillTarget;
	/** Shown under its own heading on /drills (the Anime drills, S20-T13). */
	category?: 'anime';
	/** The prompt picture as an SVG string: `target(seed, w, h).prompt`. */
	generate: (seed: number, w?: number, h?: number) => string;
}

export type DrillBrush = 'pen' | 'pencil' | 'marker';

/** The three brushes the drill toolbar offers. */
export const DRILL_BRUSHES: { id: DrillBrush; name: string; brushId: string }[] = [
	{ id: 'pen', name: 'Fine pen', brushId: 'ramon-thin-pen' },
	{ id: 'pencil', name: 'Pencil', brushId: 'deevad-2b-pencil' },
	{ id: 'marker', name: 'Marker', brushId: 'classic-marker-fat' }
];

export const SKILL_NAMES: Record<DrillSkill, string> = {
	line_confidence: 'Line confidence',
	proportions: 'Proportions & angles',
	placement: 'Placement & measuring',
	outline: 'Outlines & seeing',
	silhouette: 'Big shapes',
	tone: 'Light & dark'
};

/**
 * Loads the drills' WebAssembly (once): call it before a target is drawn. Pages that show
 * targets await it in their `load`; on the server it's loaded at start-up
 * (`hooks.server.ts`), in tests by the test setup.
 */
export async function drillsReady() {
	await init();
}

/** A drill's target from the shared crate. */
function targetOf(id: string, seed: number, w = 800, h = 600): DrillTarget {
	const t = drillTarget(id, seed >>> 0, w, h) as DrillTarget | null;
	if (!t) throw new Error(`no target for drill ${id}`);
	return t;
}

type DrillDef = Omit<Drill, 'target' | 'generate'>;

export const drills: Drill[] = (list as unknown as DrillDef[]).map((d) => ({
	...d,
	target: (seed, w = 800, h = 600) => targetOf(d.id, seed, w, h),
	generate: (seed, w = 800, h = 600) => targetOf(d.id, seed, w, h).prompt
}));

export const drillById = (id: string | null | undefined) => drills.find((d) => d.id === id);

/** Drills grouped by skill, in the order skills first appear. */
export function drillsBySkill() {
	const groups = new Map<DrillSkill | 'anime', Drill[]>();
	for (const d of drills) {
		const key = d.category ?? d.skill;
		groups.set(key, [...(groups.get(key) ?? []), d]);
	}
	return [...groups].map(([skill, list]) => ({
		skill,
		name: skill === 'anime' ? 'Anime' : SKILL_NAMES[skill],
		drills: list
	}));
}

// ---------------------------------------------------------------- results

/** One finished drill session, stored in localStorage under `pp.drills` (last 200). */
export interface DrillResult {
	id: string;
	/** ms since epoch */
	at: number;
	/** mean round score, 1–10 */
	avg: number;
	/** each round's score, 1–10 */
	rounds: number[];
}

export const DRILLS_KEY = 'pp.drills';

export function loadDrillResults(storage: Pick<Storage, 'getItem'> = localStorage): DrillResult[] {
	try {
		const v = JSON.parse(storage.getItem(DRILLS_KEY) ?? '[]');
		return Array.isArray(v) ? v : [];
	} catch {
		return [];
	}
}

export function saveDrillResult(
	r: DrillResult,
	storage: Pick<Storage, 'getItem' | 'setItem'> = localStorage
) {
	try {
		const list = [...loadDrillResults(storage), r].slice(-200);
		storage.setItem(DRILLS_KEY, JSON.stringify(list));
		queueSync();
	} catch {
		/* storage unavailable: the summary still shows, nothing is kept */
	}
}
