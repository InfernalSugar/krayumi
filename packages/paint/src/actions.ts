/**
 * Actions (Photoshop's): the filters and adjustments applied while recording, kept as a
 * named action and played back on the layer, or on each of its drawings through the cut.
 */
import type { FilterSpec } from './filters';
import type { Adjustments } from './PaintCanvas.svelte';

export type ActionStep =
	{ kind: 'filter'; filter: FilterSpec } | { kind: 'adjust'; adjust: Adjustments };

export interface SavedAction {
	name: string;
	steps: ActionStep[];
}

/** How many steps an action keeps, and how many actions are kept. */
export const MAX_STEPS = 64;
export const MAX_ACTIONS = 50;

/** Saved actions from anywhere (the app's storage): known kinds only, within the limits. */
export function readActions(v: unknown): SavedAction[] {
	if (!Array.isArray(v)) return [];
	return v
		.filter((a) => a && typeof a === 'object' && Array.isArray((a as SavedAction).steps))
		.slice(0, MAX_ACTIONS)
		.map((a) => {
			const o = a as SavedAction;
			return {
				name: typeof o.name === 'string' ? o.name.slice(0, 60) : 'Action',
				steps: o.steps
					.filter(
						(s) =>
							(s?.kind === 'filter' && s.filter && typeof s.filter.kind === 'string') ||
							(s?.kind === 'adjust' && s.adjust && typeof s.adjust === 'object')
					)
					.slice(0, MAX_STEPS)
			};
		})
		.filter((a) => a.steps.length);
}

/** What plays a step on the active layer (the canvas's own calls). */
export interface StepPlayer {
	adjustBegin(): boolean;
	filterPreview(f: FilterSpec): void;
	adjustPreview(a: Adjustments): void;
	/** whether it changed the layer (an undo step) */
	adjustCommit(): boolean;
	joinLastSteps(): void;
}

/** An action's steps on the active layer, as one undo step. How many steps changed it. */
export function playSteps(c: StepPlayer, steps: ActionStep[]): number {
	let done = 0;
	for (const s of steps) {
		if (!c.adjustBegin()) continue;
		if (s.kind === 'filter') c.filterPreview(s.filter);
		else c.adjustPreview(s.adjust);
		// (only steps that changed something are undo steps: only those are joined)
		if (!c.adjustCommit()) continue;
		if (done++) c.joinLastSteps();
	}
	return done;
}
