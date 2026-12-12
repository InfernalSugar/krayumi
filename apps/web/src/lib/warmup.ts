/**
 * The warm-up (M6-T07): a short scored routine before you draw. A few timed rounds picked
 * from the warm-up drills, played one after another; each round is scored when its time is
 * up and the next one comes by itself. At the end, a one-line summary against last week,
 * the weekly trend and the days in a row.
 *
 * The same rules as the native app's `engine/warmup.rs`: keep the two in step.
 */
import { drillById, type Drill, type DrillResult } from './drills';

/** The drills a warm-up picks from, in the order the choices show them. */
export const POOL = [
	'ghosted-lines',
	'ellipse-pages',
	'angle-matching',
	'line-weight-pressure',
	'four-corner-marks',
	'gesture-30-second'
] as const;

/** A warm-up's lengths, in minutes. */
export const LENGTHS = [3, 5, 10] as const;
/** The id a finished warm-up's average is kept under (with the drills' results). */
export const ID = 'warm-up';
/** A round's time when its drill has none of its own. */
export const ROUND_SECS = 40;
/** How long a scored round shows before the next one comes. */
export const SHOW_MS = 4000;
/** The most drills one warm-up uses. */
const MOST_DRILLS = 4;
const DAY_MS = 86_400_000;
const WEEK_MS = 7 * DAY_MS;

/** Rounds for a length: about 45 s a round, scoring included. */
export function roundsFor(minutes: number): number {
	if (minutes <= 3) return 4;
	if (minutes <= 5) return 6;
	return 12;
}

/** A round's time limit in a warm-up. */
export const roundSecs = (d: Pick<Drill, 'secondsPerRound'>) => d.secondsPerRound ?? ROUND_SECS;

/** Each drill's latest average, from the results kept. */
export function lastScores(results: DrillResult[]): Record<string, number> {
	const out: Record<string, number> = {};
	for (const r of results) out[r.id] = r.avg;
	return out;
}

/**
 * The routine: `minutes` long, from the drills `chosen` (all of the pool when none are),
 * the weakest first when `weak` (their latest scores; one never played counts as middling),
 * otherwise in an order the seed shuffles. Up to four drills, taking turns.
 */
export function plan(
	last: Record<string, number>,
	chosen: readonly string[],
	minutes: number,
	weak: boolean,
	seed: number
): string[] {
	let ids: string[] = POOL.filter(
		(id) => (chosen.length === 0 || chosen.includes(id)) && drillById(id)
	);
	if (ids.length === 0) ids = [...POOL];
	// a small shuffle of its own (the same seed, the same routine), as the native app's
	let r = seed >>> 0 || 1;
	const rnd = () => {
		r ^= r << 13;
		r >>>= 0;
		r ^= r >>> 17;
		r ^= r << 5;
		r >>>= 0;
		return r;
	};
	for (let i = ids.length - 1; i > 0; i--) {
		const j = rnd() % (i + 1);
		[ids[i], ids[j]] = [ids[j], ids[i]];
	}
	if (weak) {
		// (stable: equal scores keep the shuffle's order)
		ids = ids
			.map((id, i) => ({ id, i, s: last[id] ?? 5 }))
			.sort((a, b) => a.s - b.s || a.i - b.i)
			.map((x) => x.id);
	}
	ids = ids.slice(0, MOST_DRILLS);
	return Array.from({ length: roundsFor(minutes) }, (_, i) => ids[i % ids.length]);
}

/** The end of a warm-up: what's said about it. */
export interface Summary {
	/** "Steadier than last week: 7.2 → 7.8" */
	line: string;
	/** the last four weeks' averages, oldest first (null: no warm-up that week) */
	weeks: (number | null)[];
	/** days in a row with a drawing, a drill or a warm-up, today included */
	streak: number;
}

const mean = (v: number[]) => (v.length ? v.reduce((s, x) => s + x, 0) / v.length : null);
const f1 = (v: number) => v.toFixed(1);

/**
 * The summary for a warm-up that averaged `avg` at `now` (ms), from the results kept before
 * it; `otherDays` are the times of anything else that counts for the streak (drawings).
 */
export function summarise(
	before: DrillResult[],
	avg: number,
	now: number,
	otherDays: number[] = []
): Summary {
	const warmups = before.filter((r) => r.id === ID);
	const inWeek = (k: number) => {
		// week k back: (now - (k+1)·7 days, now - k·7 days]
		const hi = now - k * WEEK_MS;
		const lo = now - (k + 1) * WEEK_MS;
		return warmups.filter((r) => r.at > lo && r.at <= hi).map((r) => r.avg);
	};
	const lastWeek = mean(inWeek(1));
	let line: string;
	if (lastWeek === null) line = 'Your first warm-up this week. Warm up next week to see the trend.';
	else if (avg > lastWeek + 0.05) line = `Steadier than last week: ${f1(lastWeek)} → ${f1(avg)}`;
	else if (avg < lastWeek - 0.05)
		line = `A little under last week: ${f1(lastWeek)} → ${f1(avg)}. Some days are like that.`;
	else line = `As steady as last week: ${f1(lastWeek)} → ${f1(avg)}`;
	const weeks = [3, 2, 1].map((k) => mean(inWeek(k)));
	weeks.push(mean([...inWeek(0), avg]));
	// the streak: days (counted back from today) with anything done
	const today = Math.floor(now / DAY_MS);
	const days = new Set(
		[...before.map((r) => r.at), ...otherDays].map((t) => Math.floor(t / DAY_MS))
	);
	days.add(today);
	let streak = 0;
	while (days.has(today - streak)) streak++;
	return { line, weeks, streak };
}

const round1 = (v: number) => Math.round(v * 10) / 10;

/**
 * The results a finished warm-up keeps: each drill's rounds as that drill's result (so its
 * "last" score moves), then the warm-up's own average.
 */
export function resultsOf(planIds: string[], scores: number[], at: number): DrillResult[] {
	const out: DrillResult[] = [];
	planIds.forEach((id, i) => {
		if (i >= scores.length) return;
		const r = out.find((x) => x.id === id);
		if (r) r.rounds.push(scores[i]);
		else out.push({ id, at, avg: 0, rounds: [scores[i]] });
	});
	for (const r of out) r.avg = round1(mean(r.rounds) ?? 1);
	out.push({ id: ID, at, avg: round1(mean(scores) ?? 1), rounds: [...scores] });
	return out;
}

/** The drills of a plan (ids that aren't drills are left out). */
export const drillsOf = (planIds: string[]): Drill[] =>
	planIds.map((id) => drillById(id)).filter((d): d is Drill => !!d);
