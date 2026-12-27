/**
 * The Manga & anime set's pictures (#659): eye shines, twinkles and a sparkle for the
 * scatter brush, each drawn from maths with `raster.ts` (so they're ours to ship). Grey
 * tip pictures, 255 = paint, kept inside the circle of radius ~0.95 (a stamp is drawn
 * whole inside the brush's circle).
 */
import { any, disc, drawShape, ellipse, minus, regular, ring, segDist, type Inside } from './raster.ts';
import type { TextureDef } from './recipes.ts';

const SIZE = 128;

/** a line from the middle out to (x, y): `w0` half-wide at the middle, a point at the end */
const ray =
	(x: number, y: number, w0: number): Inside =>
	(u, v) => {
		const len = Math.hypot(x, y);
		const t = Math.max(0, Math.min(1, (u * x + v * y) / (len * len)));
		return segDist(u, v, 0, 0, x, y) < w0 * (1 - t) + 0.006;
	};

// ---- eye shines ----

/** the big highlight in an anime eye: an upright oval (a stamp's drag turns it, so it
 *  lies along the guide line as it's drawn: lean it by dragging that way) */
const eyeOval: Inside = ellipse(0, 0, 0.5, 0.86, 0);

/** the light reflected low in the iris: a thin smile of a crescent, pointed at both ends */
const eyeCrescent: Inside = minus(disc(0, -0.05, 0.9), disc(0, -0.42, 0.92));

/** one big round shine with smaller ones scattered round it */
const eyeDots: Inside = any(
	disc(-0.22, -0.24, 0.46),
	disc(0.46, 0.34, 0.2),
	disc(0.58, -0.42, 0.11),
	disc(-0.52, 0.56, 0.1),
	disc(0.06, 0.66, 0.07),
	disc(-0.7, -0.62, 0.06)
);

// ---- twinkles ----

/** a tall four-pointed star with thin, straight-sided rays and a round heart */
const twinkleStar: Inside = (u, v) =>
	// (tall: the side rays are shorter)
	regular(4, 0.95, 0.14)(u / 0.62, v) || disc(0, 0, 0.12)(u, v);

/** a lens glint: four long hairline rays, four short ones between them, a bright dot */
const crossGlint: Inside = any(
	ray(0.95, 0, 0.06),
	ray(-0.95, 0, 0.06),
	ray(0, 0.95, 0.06),
	ray(0, -0.95, 0.06),
	...[1, 3, 5, 7].map((k) => {
		const a = (k * Math.PI) / 4;
		return ray(Math.cos(a) * 0.42, Math.sin(a) * 0.42, 0.035);
	}),
	disc(0, 0, 0.11)
);

/** a lens flare: a hot spot in thin rings, and the ghosts of it along one line */
const flareRings: Inside = any(
	disc(0, 0, 0.15),
	ring(0, 0, 0.5, 0.06),
	ring(0, 0, 0.84, 0.035),
	disc(0.47, 0.47, 0.06),
	disc(-0.27, -0.27, 0.045)
);

/** the scatter brush's sparkle: a soft-cornered four-pointed star with a small one off it */
const scatterSparkle: Inside = any(
	(u, v) => Math.abs(u / 0.6) ** 0.7 + Math.abs(v / 0.6) ** 0.7 < 1,
	(u, v) => Math.abs((u - 0.62) / 0.22) ** 0.6 + Math.abs((v - 0.62) / 0.22) ** 0.6 < 1
);

const SHAPES: [string, string, Inside][] = [
	['eye-oval', 'Eye shine oval', eyeOval],
	['eye-crescent', 'Eye shine crescent', eyeCrescent],
	['eye-dots', 'Eye shine dots', eyeDots],
	['twinkle-star', 'Twinkle star', twinkleStar],
	['cross-glint', 'Cross glint', crossGlint],
	['flare-rings', 'Flare rings', flareRings],
	['sparkle', 'Scatter sparkle', scatterSparkle]
];

/** ids `studio-manga-<name>` */
export const MANGA_PICTURES: TextureDef[] = SHAPES.map(([id, name, inside]) => ({
	id: `studio-manga-${id}`,
	name: `Stamp: ${name}`,
	kind: 'tip',
	size: SIZE,
	draw: () => drawShape(inside, SIZE)
}));
