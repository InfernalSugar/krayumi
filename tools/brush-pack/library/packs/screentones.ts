/**
 * Screentones: comic tones as grains — dot screens of many densities and angles, line
 * and cross tones, gradation, noise, sand, sparkle, rings and bursts — plus tone erasers.
 * Every screen is drawn on a lattice that repeats exactly across its tile.
 */
import { brush, type PackDef, type Spec, type TextureDef } from '../recipes.ts';
import { clamp01, drawField, rng } from '../raster.ts';
import { fbm, white } from '../noise.ts';

const P = 'screentones';
const textures: TextureDef[] = [];
const N = 256;

function grain(slug: string, name: string, f: (x: number, y: number) => number, size = N) {
	const id = `${P}-${slug}`;
	textures.push({ id, name: `${name} (screentones)`, kind: 'grain', size, draw: () => drawField(f, size) });
	return id;
}

/** coverage of a mark of half-width `r` at distance `d` (a pixel of anti-aliasing) */
const edge = (d: number, r: number) => clamp01(r - d + 0.5);
const frac = (v: number) => v - Math.floor(v);
const tri = (v: number) => 1 - Math.abs(frac(v) * 2 - 1);

type Vec = [number, number];

/**
 * A lattice near `deg` degrees and `spacing` px whose points repeat every N px: two whole
 * vectors whose determinant divides N·(their entries).
 */
function lattice(deg: number, spacing: number): [Vec, Vec] {
	const a = (deg * Math.PI) / 180;
	const want1: Vec = [Math.cos(a) * spacing, Math.sin(a) * spacing];
	const want2: Vec = [-Math.sin(a) * spacing, Math.cos(a) * spacing];
	let best: [Vec, Vec] = [
		[Math.round(spacing), 0],
		[0, Math.round(spacing)]
	];
	let score = Infinity;
	const R = 3;
	for (let i = -R; i <= R; i++)
		for (let j = -R; j <= R; j++)
			for (let k = -R; k <= R; k++)
				for (let l = -R; l <= R; l++) {
					const v1: Vec = [Math.round(want1[0]) + i, Math.round(want1[1]) + j];
					const v2: Vec = [Math.round(want2[0]) + k, Math.round(want2[1]) + l];
					const det = v1[0] * v2[1] - v1[1] * v2[0];
					if (det <= 0) continue;
					if ([...v1, ...v2].some((e) => (N * e) % det !== 0)) continue;
					const s =
						Math.hypot(v1[0] - want1[0], v1[1] - want1[1]) + Math.hypot(v2[0] - want2[0], v2[1] - want2[1]);
					if (s < score) [score, best] = [s, [v1, v2]];
				}
	return best;
}

/** distance (px) from (x, y) to the nearest point of the lattice, and that point's cell */
function nearest([v1, v2]: [Vec, Vec], x: number, y: number, ox = 0, oy = 0) {
	const det = v1[0] * v2[1] - v1[1] * v2[0];
	const [px, py] = [x + 0.5 - ox, y + 0.5 - oy];
	const u = (px * v2[1] - py * v2[0]) / det;
	const v = (py * v1[0] - px * v1[1]) / det;
	const [fu, fv] = [frac(u), frac(v)];
	let d = 9e9;
	let dx = 0;
	let dy = 0;
	for (let i = -1; i <= 2; i++)
		for (let j = -1; j <= 2; j++) {
			const [a, b] = [fu - i, fv - j];
			const ex = a * v1[0] + b * v2[0];
			const ey = a * v1[1] + b * v2[1];
			const dd = Math.hypot(ex, ey);
			if (dd < d) [d, dx, dy] = [dd, ex, ey];
		}
	return { d, dx, dy };
}

/** a hard dot screen: dots of radius `r` */
const dots = (deg: number, spacing: number, r: number, invert = false) => {
	const L = lattice(deg, spacing);
	return (x: number, y: number) => {
		const v = edge(nearest(L, x, y).d, r);
		return invert ? 1 - v : v;
	};
};

/** lines across the normal (p, q) (whole numbers), one every k/|(p, q)| px, `w` thick */
const lines = (p: number, q: number, k: number, w: number) => {
	const sp = k / Math.hypot(p, q);
	return (x: number, y: number) => {
		const f = frac((p * (x + 0.5) + q * (y + 0.5)) / k);
		return edge(Math.min(f, 1 - f) * sp, w / 2);
	};
};

const max =
	(...fs: ((x: number, y: number) => number)[]) =>
	(x: number, y: number) =>
		Math.max(...fs.map((f) => f(x, y)));

// ---- the tones ----

const L45 = lattice(45, 5.66);
const L45w = lattice(45, 8);
const L0 = lattice(0, 6.4);
const L8 = lattice(0, 8);

const G = {
	dot45light: grain('dot-45-light', 'Light 45° dots', dots(45, 5.66, 1.3)),
	dot45mid: grain('dot-45-mid', 'Medium 45° dots', dots(45, 5.66, 2.2)),
	dot45dark: grain('dot-45-dark', 'Dark 45° dots', dots(45, 5.66, 3.0)),
	dot45fine: grain('dot-45-fine', 'Fine 45° dots', dots(45, 2.83, 0.85)),
	dot45coarse: grain('dot-45-coarse', 'Coarse 45° dots', dots(45, 11.3, 4)),
	dot0: grain('dot-0', 'Square-screen dots', dots(0, 8, 2.4)),
	polka: grain('polka', 'Polka dots', dots(45, 22.6, 6.5)),
	dot15: grain('dot-15', '15° dots', dots(15, 7, 2.3)),
	dot30: grain('dot-30', '30° dots', dots(30, 8, 2.6)),
	dot75: grain('dot-75', '75° dots', dots(75, 10, 3.6)),
	reverse: grain('dot-reverse', 'White dots on black', dots(45, 5.66, 1.9, true)),
	cone45: grain('dot-cone-45', 'Pressure dots 45°', (x, y) => {
		return clamp01(1 - nearest(L45w, x, y).d / 5.2);
	}),
	gradation: grain('gradation', 'Dot gradation', (x, y) => {
		const L = L45;
		// dots grow and shrink in a slow diagonal wave across the tile
		const r = 0.3 + 3.2 * tri((x + y) / (2 * N));
		return edge(nearest(L, x, y).d, r);
	}),
	cloud: grain('cloud-dots', 'Cloudy dot tone', (x, y) => {
		const L = L0;
		const r = 0.2 + 3.3 * clamp01((fbm(x, y, N, 4, 3, 0.5, 5) - 0.3) / 0.4);
		return edge(nearest(L, x, y).d, r);
	}),
	staggered: grain('staggered', 'Staggered dots', (x, y) => {
		const L: [Vec, Vec] = [
			[8, 0],
			[4, 8]
		];
		return edge(nearest(L, x, y).d, 2.3);
	}),
	diamond: grain('diamond-dots', 'Diamond dots', (x, y) => {
		const L = L8;
		const { dx, dy } = nearest(L, x, y);
		return edge(Math.abs(dx) + Math.abs(dy), 2.6);
	}),
	// 32 dots per tile against 30 per tile: the screens drift in and out of step twice a tile
	moire: grain('moire', 'Moiré dots', max(dots(0, 8, 1.8), (x, y) => {
		const sp = N / 30;
		const fx = frac((x + 0.5) / sp);
		const fy = frac((y + 0.5) / sp);
		return edge(Math.hypot(Math.min(fx, 1 - fx), Math.min(fy, 1 - fy)) * sp, 1.8);
	})),
	hFine: grain('lines-h-fine', 'Fine level lines', lines(0, 1, 4, 1.2)),
	hBold: grain('lines-h-bold', 'Bold level lines', lines(0, 1, 16, 6)),
	vLines: grain('lines-v', 'Upright lines', lines(5, 0, 32, 2)),
	d45: grain('lines-45', '45° lines', lines(1, 1, 8, 1.6)),
	d135: grain('lines-135', 'Thick 135° lines', lines(1, -1, 16, 4.5)),
	d30: grain('lines-30', '30° lines', lines(1, 2, 16, 2)),
	wavy: grain('lines-wavy', 'Wavy lines', (x, y) => {
		const yy = y + 2.5 * Math.sin((x / N) * Math.PI * 2 * 16);
		const f = frac((yy + 0.5) / 8);
		return edge(Math.min(f, 1 - f) * 8, 1.1);
	}),
	zigzag: grain('lines-zigzag', 'Zigzag lines', (x, y) => {
		const yy = y + 4 * tri(x / 16);
		const f = frac((yy + 0.5) / 8);
		return edge(Math.min(f, 1 - f) * 8, 1);
	}),
	dashes: grain('dashes', 'Dash tone', (x, y) => {
		// short upright dashes, every other column shifted half a step
		const col = Math.floor(x / 6);
		const yy = y + (col % 2) * 6;
		const dx = Math.abs((x % 6) + 0.5 - 3);
		const dy = Math.abs((((yy % 12) + 12) % 12) + 0.5 - 6);
		return edge(dx, 1) * edge(Math.max(0, dy - 3), 0.6);
	}),
	grid: grain('cross-grid', 'Square grid tone', max(lines(0, 1, 8, 1.2), lines(1, 0, 8, 1.2))),
	cross45: grain('cross-45', 'Diagonal cross tone', max(lines(1, 1, 16, 1.6), lines(1, -1, 16, 1.6))),
	triple: grain('cross-triple', 'Triple cross tone', max(lines(0, 1, 8, 1), lines(1, 2, 16, 1), lines(1, -2, 16, 1))),
	lineRamp: grain('line-gradation', 'Line gradation', (x, y) => {
		const w = 0.3 + 5 * tri(x / N);
		const ff = frac((y + 0.5) / 8);
		return edge(Math.min(ff, 1 - ff) * 8, w / 2);
	}),
	noiseLight: grain('noise-light', 'Light noise tone', (x, y) => (white(x, y, 3) > 0.82 ? 1 : 0)),
	noiseDark: grain('noise-dark', 'Dark noise tone', (x, y) => (white(x, y, 7) > 0.42 ? 1 : 0)),
	sand: (() => {
		const id = `${P}-sand`;
		textures.push({
			id,
			name: 'Sand tone (screentones)',
			kind: 'grain',
			size: N,
			draw: () => {
				const a = new Float32Array(N * N);
				const r = rng(17);
				for (let i = 0; i < 2200; i++) splat(a, r() * N, r() * N, 0.35 + r() ** 2 * 1.4);
				return Uint8Array.from(a, (v) => Math.round(clamp01(v) * 255));
			}
		});
		return id;
	})(),
	sparkle: (() => {
		const id = `${P}-sparkle`;
		textures.push({
			id,
			name: 'Sparkle tone (screentones)',
			kind: 'grain',
			size: N,
			draw: () => {
				const a = new Float32Array(N * N);
				const r = rng(23);
				for (let i = 0; i < 320; i++) star(a, r() * N, r() * N, 3 + r() * 6);
				for (let i = 0; i < 700; i++) splat(a, r() * N, r() * N, 0.4 + r() * 0.6);
				return Uint8Array.from(a, (v) => Math.round(clamp01(v) * 255));
			}
		});
		return id;
	})(),
	rings: grain('rings', 'Ring tone', (x, y) => {
		// rings round the middle of each 64 px cell
		const d = Math.hypot((x % 64) + 0.5 - 32, (y % 64) + 0.5 - 32);
		const f = frac(d / 6);
		return edge(Math.min(f, 1 - f) * 6, 1.1);
	}),
	burst: grain('burst', 'Burst tone', (x, y) => {
		// rays out of the middle of each 128 px cell, thinning towards it
		const [dx, dy] = [(x % 128) + 0.5 - 64, (y % 128) + 0.5 - 64];
		const d = Math.hypot(dx, dy);
		const f = frac((Math.atan2(dy, dx) / (Math.PI * 2)) * 48);
		const arc = Math.min(f, 1 - f) * ((d * Math.PI * 2) / 48);
		return edge(arc, Math.min(2, d / 40)) * clamp01((d - 6) / 6);
	}),
	brick: grain('brick', 'Brick tone', (x, y) => {
		const row = Math.floor(y / 8);
		const xx = x + (row % 2) * 8;
		const [fy, fx] = [(y % 8) + 0.5, (((xx % 16) + 16) % 16) + 0.5];
		return Math.max(edge(Math.min(fy, 8 - fy), 0.7), edge(Math.min(fx, 16 - fx), 0.7));
	}),
	speed: grain('speed-dashes', 'Speed dash tone', (x, y) => {
		// each 4 px row: dashes of its own length and gap, repeating evenly across the tile
		const row = Math.floor(y / 4);
		const n = 2 + Math.floor(white(row, 0, 41) * 5);
		const len = N / n;
		const on = 0.35 + 0.5 * white(row, 1, 43);
		const t = frac((x + white(row, 2, 47) * N) / len);
		const fy = (y % 4) + 0.5;
		return (t < on ? 1 : 0) * edge(Math.abs(fy - 2), 0.6 + white(row, 3, 53) * 0.9);
	}),
	checker: grain('checker', 'Checker tone', (x, y) => ((Math.floor(x / 3) + Math.floor(y / 3)) % 2 ? 1 : 0)),
	weave: grain('basket', 'Basket weave tone', (x, y) => {
		// blocks of three level lines, then three upright, like a woven basket
		const [bx, by] = [Math.floor(x / 16), Math.floor(y / 16)];
		const across = (bx + by) % 2 === 0;
		const t = across ? y : x;
		const f = frac((t + 0.5) / 5.33);
		return edge(Math.min(f, 1 - f) * 5.33, 1.1) * (Math.min(x % 16, y % 16) > 0 ? 1 : 0);
	})
};

/** a soft speck into an accumulator, wrapping round the tile */
function splat(a: Float32Array, cx: number, cy: number, r: number) {
	const R = Math.ceil(r + 2);
	for (let y = Math.floor(cy - R); y <= cy + R; y++)
		for (let x = Math.floor(cx - R); x <= cx + R; x++) {
			const c = clamp01(r - Math.hypot(x + 0.5 - cx, y + 0.5 - cy) + 0.5);
			const i = (((y % N) + N) % N) * N + (((x % N) + N) % N);
			if (c > a[i]) a[i] = c;
		}
}

/** a four-point sparkle star of arm length `s` */
function star(a: Float32Array, cx: number, cy: number, s: number) {
	const R = Math.ceil(s + 2);
	for (let y = Math.floor(cy - R); y <= cy + R; y++)
		for (let x = Math.floor(cx - R); x <= cx + R; x++) {
			const [dx, dy] = [Math.abs(x + 0.5 - cx), Math.abs(y + 0.5 - cy)];
			// a concave star: |x|^½ + |y|^½ under s^½
			const k = Math.sqrt(dx / s) + Math.sqrt(dy / s);
			const c = clamp01((1 - k) * s * 0.5 + 0.5);
			const i = (((y % N) + N) % N) * N + (((x % N) + N) % N);
			if (c > a[i]) a[i] = c;
		}
}

// ---- the brushes ----

type Opts = Partial<Omit<Spec, 'pack' | 'slug' | 'name' | 'description'>> & { scale?: number; strength?: number };

/** lays a tone down flat, as if cut from a sheet */
function tone(slug: string, name: string, description: string, g: string, o: Opts = {}) {
	const { scale = 1, strength = 1, ...rest } = o;
	return brush({
		pack: P,
		slug,
		name,
		description,
		size: 16,
		hardness: 0.8,
		opacity: 1,
		spacing: 3,
		...rest,
		texture: { grain: g, grainScale: scale, grainStrength: strength }
	});
}

/** a soft tone that builds up: press harder or go over it for more */
function softTone(slug: string, name: string, description: string, g: string, o: Opts = {}) {
	return tone(slug, name, description, g, { base: 'soft', size: 22, spacing: 3, ...o });
}

/** scrapes a tone out of paint */
function toneEraser(slug: string, name: string, description: string, g: string, o: Opts = {}) {
	return tone(slug, name, description, g, { eraser: true, size: 20, ...o });
}

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Screentones',
		description: 'Comic screentones to paint on: dot screens at many densities and angles, lines, crosses, gradations, noise, sparkle and tone erasers.',
		textures,
		brushes: [
			tone('dot-45-light', '10% dot tone', 'A light 45° dot screen for pale comic shading.', G.dot45light),
			tone('dot-45-mid', '30% dot tone', 'A medium 45° dot screen: the classic comic mid-tone.', G.dot45mid),
			tone('dot-45-dark', '60% dot tone', 'A dark 45° dot screen whose dots almost touch, for deep shadows.', G.dot45dark),
			tone('dot-45-fine', 'Fine dot tone', 'A very fine dot screen that reads as a soft grey from afar.', G.dot45fine),
			tone('dot-45-coarse', 'Coarse dot tone', 'Big, spaced dots on a 45° screen, a bold pop-art tone.', G.dot45coarse),
			tone('dot-0', 'Square-screen dot tone', 'Dots in straight rows and columns, a flat, newsprint look.', G.dot0),
			tone('polka', 'Polka dot tone', 'Large polka dots for clothes, backgrounds and pop-art fills.', G.polka, { size: 20 }),
			tone('dot-15', '15° dot tone', 'A dot screen turned 15°, to layer over another without a moiré.', G.dot15),
			tone('dot-30', '30° dot tone', 'A dot screen turned 30°, for a second layer of tone.', G.dot30),
			tone('dot-75', '75° dot tone', 'Wide-spaced dots on a steep 75° screen.', G.dot75),
			tone('dot-reverse', 'White dot tone', 'Black with white dots: a reversed screen for night and dark cloth.', G.reverse),
			softTone('dot-cone-45', 'Pressure dot tone', 'A soft dot tone whose dots grow as you press or go over them again.', G.cone45),
			tone('gradation', 'Dot gradation tone', 'Dots that swell and shrink across the page, a gradient screen for skies and glows.', G.gradation, { size: 20 }),
			tone('cloud-dots', 'Cloudy dot tone', 'Dots that grow and fade in soft clouds: smoke, shading and moody skies.', G.cloud, { size: 20 }),
			tone('staggered', 'Staggered dot tone', 'Dots in offset rows, a hexagon-like screen.', G.staggered),
			tone('diamond-dots', 'Diamond dot tone', 'Little diamonds instead of round dots, a crisp retro screen.', G.diamond),
			tone('moire', 'Moiré dot tone', 'Two dot screens a touch out of step, so a moiré ripples through: TV glare and op-art.', G.moire, { size: 20 }),
			tone('lines-h-fine', 'Fine line tone', 'Close, thin level lines for skies and flat shading.', G.hFine),
			tone('lines-h-bold', 'Bold stripe tone', 'Thick, widely spaced stripes for clothing and backgrounds.', G.hBold),
			tone('lines-v', 'Upright line tone', 'Thin upright lines, for rain, curtains and walls.', G.vLines),
			tone('lines-45', 'Diagonal line tone', 'Thin lines at 45°: quick comic shading.', G.d45),
			tone('lines-135', 'Heavy diagonal tone', 'Thick lines leaning the other way, a bold shadow tone.', G.d135),
			tone('lines-30', 'Shallow slant tone', 'Lines at a shallow 30° slant, for wind and speed.', G.d30),
			tone('lines-wavy', 'Wavy line tone', 'Gently wavy lines for water, cloth and dreamy backgrounds.', G.wavy),
			tone('lines-zigzag', 'Zigzag tone', 'Zigzag lines, a lively tone for shock and patterned cloth.', G.zigzag),
			tone('dashes', 'Dash tone', 'Short upright dashes in staggered rows, like rain or a textile.', G.dashes),
			tone('cross-grid', 'Grid tone', 'A square grid of thin lines, for tiles, mesh and shadow.', G.grid),
			tone('cross-45', 'Diagonal cross tone', 'Lines crossing at 45° in an open diamond mesh, for fences, nets and shadow.', G.cross45),
			tone('cross-triple', 'Triple cross tone', 'Three sets of lines crossing, the darkest line tone.', G.triple),
			tone('line-gradation', 'Line gradation tone', 'Lines that thicken and thin across the page, a striped gradient.', G.lineRamp, { size: 20 }),
			tone('noise-light', 'Light noise tone', 'A sprinkle of single-pixel noise, a pale gritty tone.', G.noiseLight),
			tone('noise-dark', 'Dark noise tone', 'Dense pixel noise, a dark grainy tone.', G.noiseDark),
			softTone('noise-soft', 'Soft noise tone', 'Chunky noise that builds up softly, for grainy gradients.', G.noiseDark, { size: 26, scale: 2 }),
			tone('sand', 'Sand tone', 'Specks of many sizes, like sand or a gritty print.', G.sand),
			softTone('sand-soft', 'Sand gradation tone', 'Sand specks that fade in softly, for ground and dusty light.', G.sand, { scale: 1.5 }),
			tone('sparkle', 'Sparkle tone', 'Twinkling four-point stars and specks: magic, shine and night skies.', G.sparkle, { size: 22 }),
			tone('rings', 'Ring tone', 'Rows of little ripple rings, a hypnotic pattern tone.', G.rings, { size: 20 }),
			tone('burst', 'Burst tone', 'Repeating sunbursts of rays, for shock and dazzle backgrounds.', G.burst, { size: 24 }),
			tone('brick', 'Brick tone', 'A brick-wall pattern of thin lines, for walls and paving.', G.brick),
			tone('speed-dashes', 'Speed dash tone', 'Level dashes of mixed lengths, for motion, wind and rushing backgrounds.', G.speed, { size: 20 }),
			tone('checker', 'Checker tone', 'A tight checkerboard that reads as a crisp 50% grey.', G.checker),
			tone('basket', 'Basket weave tone', 'Blocks of lines that turn back and forth, like a woven basket.', G.weave, { size: 20 }),
			toneEraser('erase-dots', 'Dot tone eraser', 'Rubs paint out in a dense dot screen, to scrape tone into flat colour.', G.dot45dark),
			toneEraser('erase-lines', 'Line tone eraser', 'Rubs paint out in bold diagonal stripes, for highlights scraped into black.', G.d135),
			toneEraser('erase-cloud', 'Cloudy tone eraser', 'Scrapes paint away in dots that come and go in clouds, for smoke and glints.', G.cloud, { size: 24 }),
			toneEraser('erase-noise', 'Noise tone eraser', 'A flat chisel eraser that scrapes paint away in sparse pixel noise, for worn edges and dusty light.', G.noiseLight, { ratio: 4, angle: 0, size: 26 }),
		]
	}
];
