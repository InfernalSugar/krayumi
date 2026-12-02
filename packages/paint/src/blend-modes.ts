import type { BlendMode } from './PaintCanvas.svelte';

/** The blend modes, grouped as Photoshop groups them (the engine's `Blend::GROUPS`): a
 * layer's, and the brush's (painting in a mode). */
export const BLEND_GROUPS: { name: string; modes: { id: BlendMode; label: string }[] }[] = [
	{
		name: 'Normal',
		modes: [
			{ id: 'normal', label: 'Normal' }
		]
	},
	{
		name: 'Darken',
		modes: [
			{ id: 'darken', label: 'Darken' },
			{ id: 'multiply', label: 'Multiply' },
			{ id: 'color-burn', label: 'Color Burn' },
			{ id: 'linear-burn', label: 'Linear Burn' },
			{ id: 'darker-color', label: 'Darker Color' }
		]
	},
	{
		name: 'Lighten',
		modes: [
			{ id: 'lighten', label: 'Lighten' },
			{ id: 'screen', label: 'Screen' },
			{ id: 'color-dodge', label: 'Color Dodge' },
			{ id: 'add', label: 'Linear Dodge (Add)' },
			{ id: 'lighter-color', label: 'Lighter Color' }
		]
	},
	{
		name: 'Contrast',
		modes: [
			{ id: 'overlay', label: 'Overlay' },
			{ id: 'soft-light', label: 'Soft Light' },
			{ id: 'hard-light', label: 'Hard Light' },
			{ id: 'vivid-light', label: 'Vivid Light' },
			{ id: 'linear-light', label: 'Linear Light' },
			{ id: 'pin-light', label: 'Pin Light' },
			{ id: 'hard-mix', label: 'Hard Mix' }
		]
	},
	{
		name: 'Compare',
		modes: [
			{ id: 'difference', label: 'Difference' },
			{ id: 'exclusion', label: 'Exclusion' },
			{ id: 'subtract', label: 'Subtract' },
			{ id: 'divide', label: 'Divide' }
		]
	},
	{
		name: 'Colour',
		modes: [
			{ id: 'hue', label: 'Hue' },
			{ id: 'saturation', label: 'Saturation' },
			{ id: 'color', label: 'Color' },
			{ id: 'luminosity', label: 'Luminosity' }
		]
	}
];

export const BLENDS = BLEND_GROUPS.flatMap((g) => g.modes);
