import { describe, expect, it } from 'vitest';
import {
	BANNED,
	BRUSH_LICENCES,
	isBrushLicence,
	mayUpload,
	standing,
	STRIKE_LIFETIME_MS,
	type Strike
} from './brush-rules';

const DAY = 24 * 60 * 60 * 1000;
const NOW = Date.UTC(2027, 0, 1);
const s = (severity: Strike['severity'], daysAgo: number): Strike => ({
	severity,
	at: NOW - daysAgo * DAY
});

describe('licences', () => {
	it('has the three the owner chose, and only CC0 lets people share the files', () => {
		expect(BRUSH_LICENCES.map((l) => l.id)).toEqual(['personal', 'commercial', 'cc0']);
		for (const l of BRUSH_LICENCES) {
			const sharingBanned = (l.forbids as readonly string[]).some((f) => /re-upload/.test(f));
			expect(sharingBanned).toBe(l.id !== 'cc0');
		}
	});
	it('checks ids', () => {
		expect(isBrushLicence('commercial')).toBe(true);
		expect(isBrushLicence('mit')).toBe(false);
		expect(isBrushLicence(undefined)).toBe(false);
	});
});

describe('banned list', () => {
	it('covers stolen, AI-made, sexual, hate and CSAM, and CSAM is illegal', () => {
		const ids = BANNED.map((b) => b.id);
		for (const id of ['stolen', 'ai-made', 'sexual', 'hate', 'csam']) expect(ids).toContain(id);
		expect(BANNED.find((b) => b.id === 'csam')!.severity).toBe('illegal');
	});
});

describe('strike ladder', () => {
	it('no strikes: ok', () => {
		expect(standing([], NOW)).toEqual({ state: 'ok', points: 0 });
	});
	it('one strike: a warning, uploads still allowed', () => {
		const st = standing([s('normal', 1)], NOW);
		expect(st).toEqual({ state: 'warned', points: 1 });
		expect(mayUpload(st)).toBe(true);
	});
	it('two points: 7 days without uploads, then back to warned', () => {
		const strikes = [s('normal', 20), s('normal', 2)];
		const st = standing(strikes, NOW);
		expect(st).toEqual({ state: 'paused', points: 2, until: NOW + 5 * DAY });
		expect(mayUpload(st)).toBe(false);
		expect(standing(strikes, NOW + 6 * DAY).state).toBe('warned');
	});
	it('a severe strike counts double', () => {
		expect(standing([s('severe', 0)], NOW)).toMatchObject({ state: 'paused', points: 2 });
	});
	it('three points: 30 days', () => {
		expect(standing([s('normal', 50), s('severe', 10)], NOW)).toEqual({
			state: 'paused',
			points: 3,
			until: NOW + 20 * DAY
		});
	});
	it('four points: banned from uploading', () => {
		const st = standing([s('severe', 100), s('severe', 3)], NOW);
		expect(st).toEqual({ state: 'banned', points: 4 });
		expect(mayUpload(st)).toBe(false);
	});
	it('strikes older than a year stop counting', () => {
		const old = { severity: 'severe' as const, at: NOW - STRIKE_LIFETIME_MS - DAY };
		expect(standing([old, old, s('normal', 1)], NOW)).toEqual({ state: 'warned', points: 1 });
	});
	it('CSAM closes the account for good, however old', () => {
		const st = standing([{ severity: 'illegal', at: NOW - 10 * STRIKE_LIFETIME_MS }], NOW);
		expect(st).toEqual({ state: 'closed' });
		expect(mayUpload(st)).toBe(false);
	});
	it('ignores strikes dated in the future', () => {
		expect(standing([s('severe', -5)], NOW)).toEqual({ state: 'ok', points: 0 });
	});
});
