/**
 * Liquify's modes (Procreate's), as the engine names them (crates/brush: `LiquifyMode`).
 */

export type LiquifyMode =
	'push' | 'twirl-left' | 'twirl-right' | 'pinch' | 'expand' | 'crystals' | 'edge' | 'reconstruct';

export const LIQUIFY_MODES: { id: LiquifyMode; label: string }[] = [
	{ id: 'push', label: 'Push' },
	{ id: 'twirl-left', label: 'Twirl left' },
	{ id: 'twirl-right', label: 'Twirl right' },
	{ id: 'pinch', label: 'Pinch' },
	{ id: 'expand', label: 'Expand' },
	{ id: 'crystals', label: 'Crystals' },
	{ id: 'edge', label: 'Edge' },
	{ id: 'reconstruct', label: 'Reconstruct' }
];

/** Modes that keep working while the pen is held still (push needs it to move). */
export const worksHeldStill = (m: LiquifyMode) => m !== 'push' && m !== 'edge';

/** How hard a dab pushes: the strength, times the pen's pressure when that's on. */
export function dabStrength(strength: number, pressure: number | null, usePressure: boolean) {
	if (!usePressure || pressure === null || pressure <= 0) return strength;
	return strength * Math.min(1, pressure * 1.5);
}
