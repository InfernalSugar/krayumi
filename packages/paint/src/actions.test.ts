import { describe, expect, it } from 'vitest';
import { playSteps, readActions, type ActionStep } from './actions';
import { pickFilter } from './filters';

describe('actions', () => {
	it('play their steps as one undo step', () => {
		const log: string[] = [];
		const c = {
			adjustBegin: () => (log.push('begin'), true),
			filterPreview: (f: { kind: string }) => log.push(`filter ${f.kind}`),
			adjustPreview: () => log.push('adjust'),
			adjustCommit: () => (log.push('commit'), true),
			joinLastSteps: () => log.push('join')
		};
		const steps: ActionStep[] = [
			{ kind: 'filter', filter: pickFilter('invert') },
			{
				kind: 'adjust',
				adjust: { hue: 30, saturation: 0, brightness: 0, contrast: 0, blur: 0, recolour: null }
			}
		];
		expect(playSteps(c, steps)).toBe(2);
		expect(log).toEqual(['begin', 'filter invert', 'commit', 'begin', 'adjust', 'commit', 'join']);
	});

	it('read only actions that make sense', () => {
		expect(
			readActions([
				{ name: 'A', steps: [{ kind: 'filter', filter: pickFilter('gaussian') }, { kind: 'x' }] },
				{ name: 'empty', steps: [] },
				'x'
			])
		).toEqual([{ name: 'A', steps: [{ kind: 'filter', filter: pickFilter('gaussian') }] }]);
	});

	it('join only the steps that changed something', () => {
		let joins = 0;
		const c = {
			adjustBegin: () => true,
			filterPreview: () => {},
			adjustPreview: () => {},
			adjustCommit: () => false,
			joinLastSteps: () => joins++
		};
		const step: ActionStep = { kind: 'filter', filter: pickFilter('invert') };
		expect(playSteps(c, [step, step])).toBe(0);
		expect(joins).toBe(0);
	});
});
