/**
 * Halftone grains drawn from maths (screentone dots and lines, like printed comics), for
 * the Studio sets' halftone shaders. Repeating grey pictures (255 = paint), plain
 * TypeScript with no imports: tools/brush-pack/studio-sets.mjs uses them too.
 */

export interface HalftoneGrain {
	id: string;
	name: string;
	w: number;
	h: number;
	px: Uint8Array;
}

const N = 128;

/** coverage of a disc of radius `r` at distance `d` (a pixel of anti-aliasing) */
const edge = (d: number, r: number) => Math.min(1, Math.max(0, r - d + 0.5));

/** dots on a 45° screen: one at every 16 px, and one between each four */
function dots(r: number): Uint8Array {
	const px = new Uint8Array(N * N);
	const s = 16;
	for (let y = 0; y < N; y++)
		for (let x = 0; x < N; x++) {
			const near = (ox: number) => {
				const dx = (((x + 0.5 - ox) % s) + s) % s;
				const dy = (((y + 0.5 - ox) % s) + s) % s;
				return Math.hypot(Math.min(dx, s - dx), Math.min(dy, s - dy));
			};
			const d = Math.min(near(0), near(s / 2));
			px[y * N + x] = Math.round(edge(d, r) * 255);
		}
	return px;
}

/** level lines every 8 px */
function lines(thick: number): Uint8Array {
	const px = new Uint8Array(N * N);
	for (let y = 0; y < N; y++) {
		const d = Math.abs(((y + 0.5) % 8) - 4);
		const v = Math.round(edge(d, thick / 2) * 255);
		px.fill(v, y * N, (y + 1) * N);
	}
	return px;
}

let made: HalftoneGrain[] | null = null;

export function halftoneGrains(): HalftoneGrain[] {
	made ??= [
		{ id: 'grain-halftone-dots', name: 'Screentone dots', w: N, h: N, px: dots(4.2) },
		{ id: 'grain-halftone-lines', name: 'Screentone lines', w: N, h: N, px: lines(3) }
	];
	return made;
}
