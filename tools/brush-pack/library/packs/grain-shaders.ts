/**
 * Grain shaders: soft and hard shading brushes, each carrying its own grain drawn here
 * from tileable noise (fine and coarse noise, sand, paper fibre, mottling, cells, linen,
 * dust, grit, marble, wood, dither…).
 */
import { brush, type PackDef, type Spec, type TextureDef } from '../recipes.ts';
import { clamp01, drawField, rng } from '../raster.ts';
import { fbm, levels, value, white, worley } from '../noise.ts';

const P = 'grain-shaders';
const textures: TextureDef[] = [];

/** a tileable grain from a field 0–1 (255 = paint) */
function grain(slug: string, name: string, size: number, f: (x: number, y: number) => number) {
	const id = `${P}-${slug}`;
	textures.push({ id, name: `${name} (grain shaders)`, kind: 'grain', size, draw: () => drawField(f, size) });
	return id;
}

/** a grain drawn by marks (discs, strokes) that wrap round the tile */
function marks(slug: string, name: string, size: number, paint: (m: Marks) => void, base = 0, invert = false) {
	const id = `${P}-${slug}`;
	textures.push({
		id,
		name: `${name} (grain shaders)`,
		kind: 'grain',
		size,
		draw: () => {
			const m = new Marks(size, base);
			paint(m);
			return m.out(invert);
		}
	});
	return id;
}

class Marks {
	a: Float32Array;
	n: number;
	constructor(n: number, base: number) {
		this.n = n;
		this.a = new Float32Array(n * n).fill(base);
	}
	put(x: number, y: number, v: number) {
		const n = this.n;
		const i = (((Math.floor(y) % n) + n) % n) * n + (((Math.floor(x) % n) + n) % n);
		if (v > this.a[i]) this.a[i] = v;
	}
	/** a disc, soft edge `soft` px */
	disc(cx: number, cy: number, r: number, v = 1, soft = 0.8) {
		const R = Math.ceil(r + soft + 1);
		for (let y = Math.floor(cy - R); y <= cy + R; y++)
			for (let x = Math.floor(cx - R); x <= cx + R; x++) {
				const d = Math.hypot(x + 0.5 - cx, y + 0.5 - cy);
				const c = clamp01((r - d) / soft + 0.5);
				if (c > 0) this.put(x, y, v * c);
			}
	}
	/** a straight stroke of half-width `w` */
	seg(ax: number, ay: number, bx: number, by: number, w: number, v = 1) {
		const len = Math.hypot(bx - ax, by - ay);
		const steps = Math.max(1, Math.ceil(len * 2));
		for (let s = 0; s <= steps; s++) {
			const t = s / steps;
			this.disc(ax + (bx - ax) * t, ay + (by - ay) * t, w, v, 0.7);
		}
	}
	out(invert: boolean) {
		const px = new Uint8Array(this.n * this.n);
		for (let i = 0; i < px.length; i++) {
			const v = clamp01(this.a[i]);
			px[i] = Math.round((invert ? 1 - v : v) * 255);
		}
		return px;
	}
}

// ---- the grains ----

const G = {
	fine: grain('fine-noise', 'Fine noise', 128, (x, y) => levels(white(x, y, 11), 0.15, 0.95)),
	coarse: grain('coarse-noise', 'Coarse noise', 128, (x, y) => levels(fbm(x, y, 128, 12, 2, 0.45, 3), 0.38, 0.62)),
	blocky: grain('blocky-noise', 'Blocky noise', 128, (x, y) =>
		white(Math.floor(x / 3), Math.floor(y / 3), 5) > 0.45 ? 1 : 0.15
	),
	sand: grain('sand', 'Sand', 256, (x, y) => {
		const w = white(x, y, 21);
		const clump = fbm(x, y, 256, 16, 2, 0.5, 4);
		return w > 0.72 - clump * 0.25 ? 0.6 + w * 0.4 : 0.05;
	}),
	fibre: marks(
		'paper-fibre',
		'Paper fibre',
		256,
		(m) => {
			const r = rng(31);
			for (let i = 0; i < 2600; i++) {
				let [x, y] = [r() * 256, r() * 256];
				let a = r() * Math.PI * 2;
				const len = 6 + r() * 22;
				const v = 0.5 + r() * 0.5;
				for (let s = 0; s < len; s += 2) {
					const [nx, ny] = [x + Math.cos(a) * 2, y + Math.sin(a) * 2];
					m.seg(x, y, nx, ny, 0.45, v);
					[x, y] = [nx, ny];
					a += (r() - 0.5) * 0.5;
				}
			}
		},
		0,
		true
	),
	mottled: grain('mottled', 'Mottled', 256, (x, y) => levels(fbm(x, y, 256, 12, 4, 0.55, 7), 0.45, 0.55)),
	cells: grain('cellular', 'Cellular', 256, (x, y) => levels(1 - worley(x, y, 256, 14, 9), 0.25, 0.85)),
	pebbled: grain('pebbled', 'Pebbled', 256, (x, y) => levels(worley(x, y, 256, 18, 13, true), 0.02, 0.35)),
	smudgy: grain('smudgy', 'Smudgy', 256, (x, y) => levels(fbm(x, y, 256, 6, 3, 0.6, 17), 0.33, 0.55)),
	streaky: grain('streaky', 'Streaky', 256, (x, y) => levels(fbm(x, y * 6, 256, 4, 3, 0.5, 19), 0.3, 0.7)),
	linen: grain('linen', 'Linen weave', 128, (x, y) => {
		// 32 threads each way, each its own thickness, over and under
		const [i, j] = [Math.floor(x / 4), Math.floor(y / 4)];
		const [fx, fy] = [(x % 4) / 4, (y % 4) / 4];
		const warp = Math.sin(fx * Math.PI) * (0.6 + 0.4 * white(i, 0, 23));
		const weft = Math.sin(fy * Math.PI) * (0.6 + 0.4 * white(0, j, 29));
		return (i + j) % 2 ? warp * 0.9 + weft * 0.3 : weft * 0.9 + warp * 0.3;
	}),
	dust: marks('dust', 'Dust specks', 256, (m) => {
		const r = rng(41);
		for (let i = 0; i < 1800; i++) m.disc(r() * 256, r() * 256, 0.4 + r() ** 3 * 2.6, 0.6 + r() * 0.4);
	}),
	grit: grain('grit', 'Grit', 128, (x, y) => {
		const clump = value(x, y, 128, 16, 37);
		return white(x, y, 31) > 0.85 - clump * 0.5 ? 1 : 0;
	}),
	twill: grain('twill', 'Twill', 128, (x, y) => {
		const t = (((x + y) % 8) + 8) % 8;
		const band = Math.sin((t / 8) * Math.PI);
		return band * (0.7 + 0.3 * value(x, y, 128, 32, 43));
	}),
	marble: grain('marble', 'Marble veins', 256, (x, y) => {
		const w = fbm(x, y, 256, 4, 5, 0.55, 47);
		const s = Math.abs(Math.sin(((x + y) / 256) * Math.PI * 4 + w * 9));
		return s ** 1.5;
	}),
	wood: grain('wood', 'Wood grain', 256, (x, y) => {
		const w = fbm(x, y, 256, 4, 4, 0.5, 53);
		const s = 0.5 + 0.5 * Math.sin((y / 256) * Math.PI * 2 * 12 + w * 14);
		return 0.15 + 0.85 * s ** 2;
	}),
	ridged: grain('ridged', 'Ridged', 256, (x, y) => levels(1 - Math.abs(fbm(x, y, 256, 6, 4, 0.5, 59) * 2 - 1), 0.55, 0.95)),
	pores: grain('pores', 'Pores', 128, (x, y) => (worley(x, y, 128, 22, 61) < 0.22 ? 0.1 : 1)),
	tooth: grain('tooth', 'Charcoal tooth', 128, (x, y) => levels(fbm(x, y, 128, 16, 3, 0.6, 67), 0.42, 0.6)),
	foam: grain('foam', 'Foam', 256, (x, y) => (worley(x, y, 256, 16, 71, true) < 0.1 ? 1 : 0.2)),
	brushed: grain('brushed', 'Brushed', 256, (x, y) => levels(fbm(x, y * 14, 256, 6, 3, 0.6, 73), 0.25, 0.75)),
	felt: marks('felt', 'Felt', 256, (m) => {
		const r = rng(79);
		// many short, thin, slightly bent fibres matted together
		for (let i = 0; i < 2400; i++) {
			let [x, y] = [r() * 256, r() * 256];
			let a = r() * Math.PI * 2;
			const len = 4 + r() * 10;
			const v = 0.45 + r() * 0.55;
			for (let s = 0; s < len; s += 2) {
				const [nx, ny] = [x + Math.cos(a) * 2, y + Math.sin(a) * 2];
				m.seg(x, y, nx, ny, 0.3, v);
				[x, y] = [nx, ny];
				a += (r() - 0.5) * 0.7;
			}
		}
	}),
	facets: grain('facets', 'Crumpled facets', 256, (x, y) => {
		// constant grey per cell (the cell of the nearest jittered point)
		const c = 10;
		const [fx, fy] = [(x / 256) * c, (y / 256) * c];
		let best = 9;
		let id = 0;
		for (let j = -1; j <= 1; j++)
			for (let i = -1; i <= 1; i++) {
				const [gx, gy] = [Math.floor(fx) + i, Math.floor(fy) + j];
				const [wx, wy] = [((gx % c) + c) % c, ((gy % c) + c) % c];
				const d = Math.hypot(fx - gx - white(wx, wy, 83), fy - gy - white(wx, wy, 89));
				if (d < best) [best, id] = [d, white(wx, wy, 97)];
			}
		// three clear strengths, so facets read as flat planes
		return id < 0.3 ? 0.18 : id < 0.65 ? 0.5 : 1;
	}),
	rain: grain('rain', 'Rain streaks', 256, (x, y) => levels(fbm(x * 10, y, 256, 6, 2, 0.5, 101), 0.38, 0.68)),
	stucco: grain('stucco', 'Stucco', 256, (x, y) =>
		levels(fbm(x, y, 256, 32, 3, 0.55, 103) * 0.6 + (1 - worley(x, y, 256, 24, 107)) * 0.4, 0.4, 0.7)
	),
	dapple: grain('dapple', 'Dappled light', 256, (x, y) => {
		const v = fbm(x, y, 256, 16, 2, 0.4, 109);
		return v > 0.53 ? 1 : v > 0.47 ? (v - 0.47) / 0.06 : 0;
	}),
	ripples: grain('ripples', 'Ripple cells', 256, (x, y) => 0.5 + 0.5 * Math.cos(worley(x, y, 256, 8, 131) * 28)),
	dither: grain('dither', 'Ordered dither', 128, (x, y) => {
		// 8 × 8 Bayer matrix: buildup darkens it step by step
		const b = (i: number, j: number, n: number): number =>
			n === 1 ? 0 : 4 * b(i % (n / 2), j % (n / 2), n / 2) + [0, 2, 3, 1][((i >= n / 2 ? 1 : 0) << 1) | (j >= n / 2 ? 1 : 0)];
		return 1 - b(x % 8, y % 8, 8) / 64;
	}),
	scales: grain('scales', 'Scales', 128, (x, y) => {
		// overlapping arcs every 16 px, offset by half each row
		const row = Math.floor(y / 8);
		const ox = row % 2 ? 8 : 0;
		const cx = Math.floor((x + ox) / 16) * 16 + 8 - ox;
		const d = Math.hypot(x - cx, y - row * 8);
		return clamp01(d / 9) ** 2.5;
	}),
	speckle: grain('speckle', 'Granite speckle', 256, (x, y) => {
		const w = white(x, y, 113);
		const base = 0.45 + 0.25 * fbm(x, y, 256, 8, 3, 0.5, 127);
		return w > 0.96 ? 0 : w < 0.04 ? 1 : base;
	})
};

// ---- the brushes ----

type Opts = Partial<Omit<Spec, 'pack' | 'slug' | 'name' | 'description'>> & {
	scale?: number;
	strength?: number;
};

/** a soft shader (airbrush that builds up) on a grain */
function soft(slug: string, name: string, description: string, g: string, o: Opts = {}) {
	const { scale = 1, strength = 1, ...rest } = o;
	return brush({
		pack: P,
		slug,
		name,
		description,
		base: 'soft',
		size: 24,
		spacing: 3,
		opacity: 1,
		...rest,
		texture: { grain: g, grainScale: scale, grainStrength: strength, ...rest.texture }
	});
}

/** a hard-edged shader: flat, crisp-edged patches of the grain */
function hard(slug: string, name: string, description: string, g: string, o: Opts = {}) {
	const { scale = 1, strength = 1, ...rest } = o;
	return brush({
		pack: P,
		slug,
		name,
		description,
		size: 14,
		hardness: 0.92,
		opacity: 0.85,
		opacityPressure: 0.6,
		spacing: 3,
		...rest,
		texture: { grain: g, grainScale: scale, grainStrength: strength, ...rest.texture }
	});
}

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Grain shaders',
		description: 'Soft and hard shading brushes that carry their own grain: noise, sand, fibre, cells, linen, dust, marble and more.',
		textures,
		brushes: [
			soft('fine-noise', 'Fine noise shader', 'A soft shader full of pixel-fine noise, for subtle gritty gradients.', G.fine, { scale: 0.8, strength: 0.9 }),
			hard('fine-noise-hard', 'Fine noise block-in', 'A hard-edged fill with fine noise, for flat grainy shapes.', G.fine, { scale: 1, strength: 0.7 }),
			soft('coarse-noise', 'Coarse noise shader', 'Soft shading broken into chunky, rounded noise blobs.', G.coarse, { scale: 1.2 }),
			soft('blocky-noise', 'Blocky noise shader', 'Shading in square-ish noise blocks, a lo-fi digital grain.', G.blocky, { scale: 1, strength: 0.95 }),
			soft('sand', 'Sand grain shader', 'Builds up like blown sand: clumps of loose specks.', G.sand, { scale: 0.8 }),
			hard('sand-hard', 'Sandpaper fill', 'A crisp-edged fill with sandpaper speckle, for gritty flat colour.', G.sand, { scale: 1.1, strength: 0.85 }),
			soft('paper-fibre', 'Paper fibre shader', 'Soft shading that skips over pale paper fibres, like pastel on rag paper.', G.fibre, { scale: 1 }),
			hard('paper-fibre-hard', 'Fibre board fill', 'A hard fill streaked with fibres, like colour on cardboard.', G.fibre, { scale: 1.6 }),
			soft('mottled', 'Mottled shader', 'Soft, cloudy mottling: for skin, stone and weathered walls.', G.mottled, { scale: 1, size: 26 }),
			hard('mottled-fine', 'Mottled stone fill', 'A hard fill of small, close mottling, for stone, plaster and weathered skin.', G.mottled, { scale: 0.45 }),
			soft('cellular', 'Cellular shader', 'Shading in rounded cell blobs, like sponge or cork.', G.cells, { scale: 1 }),
			hard('pebbled', 'Pebbled fill', 'A hard fill split by fine lines into pebbles, like leather or pebbled card.', G.pebbled, { scale: 1, strength: 0.9 }),
			soft('pebbled-soft', 'Pebble grain shader', 'Soft shading on a pebbled surface: the paint gathers in the pebbles.', G.pebbled, { scale: 0.6 }),
			soft('smudgy', 'Smudgy shader', 'A very soft, blotchy shader for smudged, uneven shadows.', G.smudgy, { scale: 1, size: 24, opacity: 0.9 }),
			soft('streaky', 'Streaky shader', 'Soft shading pulled into horizontal streaks, like a dry wipe.', G.streaky, { scale: 1 }),
			soft('linen', 'Linen shader', 'Shading that shows a woven linen texture underneath.', G.linen, { scale: 1 }),
			hard('linen-hard', 'Canvas weave fill', 'A crisp fill on a coarse woven weave, like paint on burlap.', G.linen, { scale: 2 }),
			soft('dust', 'Dusty shader', 'Builds up as scattered dust specks of many sizes.', G.dust, { scale: 1 }),
			soft('dust-big', 'Speckled dust shader', 'Larger, sparser specks: for dusty light and starry noise.', G.dust, { scale: 2, size: 20 }),
			soft('grit', 'Gritty shader', 'Hard, harsh grit in clumps: rough shadows with bite.', G.grit, { scale: 1 }),
			hard('grit-hard', 'Grit fill', 'A hard-edged patch of harsh clumped grit.', G.grit, { scale: 1.5, strength: 0.9 }),
			soft('twill', 'Twill shader', 'Shading over a fine diagonal twill, like denim.', G.twill, { scale: 1 }),
			soft('marble', 'Marble vein shader', 'Shading broken by wandering pale veins, like marble.', G.marble, { scale: 1.2 }),
			hard('wood', 'Wood grain fill', 'A hard fill with flowing wood-grain lines.', G.wood, { scale: 1, strength: 0.85 }),
			soft('wood-soft', 'Wood grain shader', 'Soft shading that picks out wavy wood-grain bands.', G.wood, { scale: 0.6 }),
			soft('ridged', 'Ridged shader', 'Shading in thin, branching ridges, like crumpled foil or bark.', G.ridged, { scale: 1 }),
			hard('pores', 'Pore fill', 'A hard fill pitted with tiny holes: skin, sponge and pumice.', G.pores, { scale: 1, strength: 0.9 }),
			soft('ripples', 'Ripple cell shader', 'Shading in little rings of ripples, like lichen, agate or water drops.', G.ripples, { scale: 1 }),
			soft('tooth', 'Charcoal tooth shader', 'Shading that catches only the tops of a toothy paper.', G.tooth, { scale: 1 }),
			brush({
				pack: P,
				slug: 'tooth-pencil',
				name: 'Toothy pencil shader',
				description: 'A pencil-like shader that drags across a toothy grain: light at the start, builds as you go over it.',
				base: 'pencil',
				size: 10,
				opacity: 0.35,
				texture: { grain: G.tooth, grainScale: 0.7, grainStrength: 1 }
			}),
			soft('foam', 'Foam shader', 'Shading as a net of thin bubble walls, like sea foam or lace.', G.foam, { scale: 1, opacity: 0.9 }),
			soft('brushed', 'Brushed metal shader', 'Soft shading in fine horizontal scratches, like brushed steel.', G.brushed, { scale: 1 }),
			soft('felt', 'Felt shader', 'Shading over loose, crossing fibres, like felt or hair.', G.felt, { scale: 1, strength: 0.9 }),
			hard('facets', 'Crumpled facet fill', 'A hard fill in flat facets of different strength, like crumpled paper.', G.facets, { scale: 0.6, strength: 1, opacity: 1, hardness: 0.75 }),
			soft('rain', 'Rain streak shader', 'Shading in thin vertical streaks, for rain, glass and drizzle.', G.rain, { scale: 1 }),
			soft('stucco', 'Stucco shader', 'A bumpy plaster texture for walls and rough surfaces.', G.stucco, { scale: 1 }),
			soft('dapple', 'Dappled light shader', 'Paint only lands in big soft-edged patches, like sun through leaves.', G.dapple, { scale: 0.55, size: 28 }),
			hard('dither', 'Dither step shader', 'Builds up in neat dither steps as you go over it again, like an old screen.', G.dither, {
				scale: 2,
				opacity: 0.6,
				opacityPressure: 0.3,
				hardness: 0.7
			}),
			soft('scales', 'Scale pattern shader', 'Shading that brings out overlapping scales, for fish, dragons and roof tiles.', G.scales, { scale: 1 }),
			hard('speckle', 'Granite speckle fill', 'A hard fill with dark and light flecks, like granite or terrazzo.', G.speckle, { scale: 1 })
		]
	}
];
