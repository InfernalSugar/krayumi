// The colour space the open project's numbers are in, for everything that shows a colour
// as a swatch (the colour panel, swatches, palettes): a Display P3 project's `#rrggbb`
// is a P3 colour, so its swatches are drawn as one (`color(display-p3 …)`), wider on a
// wide-gamut screen, as the canvas shows it. The studio sets it when a project opens or its
// colours change.
import { cssColour, type ColourSpace } from './colour-space';

export const display = $state<{ space: ColourSpace }>({ space: 'srgb' });

/** The CSS for a swatch of `hex` (the project's numbers). */
export const swatch = (hex: string) => cssColour(hex, display.space);

/** CSS for the hue strip: the six hues as the project's numbers. */
export const hueStrip = () => {
	const stops = ['#ff0000', '#ffff00', '#00ff00', '#00ffff', '#0000ff', '#ff00ff', '#ff0000'];
	return `linear-gradient(to right, ${stops.map(swatch).join(', ')})`;
};
