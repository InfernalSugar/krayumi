/**
 * Retro print: the textures of old printing — stencil-duplicator grain, misregistered screens,
 * letterpress and worn ink, newsprint and pulp-comic dots, photocopy toner, offset
 * rosettes, mezzotint, linocut and mid-century textures. All drawn from maths.
 */
import { brush, type PackDef, type Spec, type TextureDef } from '../recipes.ts';
import { clamp01, drawField, drawShape, polar, rng, segDist, type Inside } from '../raster.ts';
import { fbm, levels, value, white, worley } from '../noise.ts';

const P = 'retro-print';
const textures: TextureDef[] = [];
const N = 256;

function grain(slug: string, name: string, f: (x: number, y: number) => number, size = N) {
	const id = `${P}-${slug}`;
	textures.push({ id, name: `${name} (retro print)`, kind: 'grain', size, draw: () => drawField(f, size) });
	return id;
}

function tip(slug: string, name: string, f: (u: number, v: number) => number, size = 128) {
	const id = `${P}-${slug}`;
	textures.push({
		id,
		name: `${name} (retro print)`,
		kind: 'tip',
		size,
		draw: () => drawField((x, y) => f(((x + 0.5) / size) * 2 - 1, ((y + 0.5) / size) * 2 - 1), size)
	});
	return id;
}

function shapeTip(slug: string, name: string, inside: Inside, size = 128) {
	const id = `${P}-${slug}`;
	textures.push({ id, name: `${name} (retro print)`, kind: 'tip', size, draw: () => drawShape(inside, size) });
	return id;
}

/** marks that wrap round the tile */
function marks(slug: string, name: string, base: number, paint: (put: Put, seg: Seg) => void) {
	const id = `${P}-${slug}`;
	textures.push({
		id,
		name: `${name} (retro print)`,
		kind: 'grain',
		size: N,
		draw: () => {
			const a = new Float32Array(N * N).fill(base);
			const put: Put = (x, y, v) => {
				a[(((y % N) + N) % N) * N + (((x % N) + N) % N)] = v;
			};
			const seg: Seg = (ax, ay, bx, by, w, v) => {
				const R = Math.ceil(w + 2);
				for (let y = Math.floor(Math.min(ay, by) - R); y <= Math.max(ay, by) + R; y++)
					for (let x = Math.floor(Math.min(ax, bx) - R); x <= Math.max(ax, bx) + R; x++) {
						const c = edge(segDist(x + 0.5, y + 0.5, ax, ay, bx, by), w);
						if (c > 0) {
							const i = (((y % N) + N) % N) * N + (((x % N) + N) % N);
							a[i] = a[i] * (1 - c) + v * c;
						}
					}
			};
			paint(put, seg);
			return Uint8Array.from(a, (v) => Math.round(clamp01(v) * 255));
		}
	});
	return id;
}
type Put = (x: number, y: number, v: number) => void;
type Seg = (ax: number, ay: number, bx: number, by: number, w: number, v: number) => void;

const edge = (d: number, r: number) => clamp01(r - d + 0.5);
const frac = (v: number) => v - Math.floor(v);

/** distance to the nearest dot of a square screen, spacing `s` (dividing N), turned 0° or 45° */
function screen(x: number, y: number, s: number, deg45 = false, ox = 0, oy = 0) {
	const [px, py] = [x + 0.5 - ox, y + 0.5 - oy];
	const near = (qx: number, qy: number) => {
		const [dx, dy] = [frac(qx / s) * s, frac(qy / s) * s];
		return Math.hypot(Math.min(dx, s - dx), Math.min(dy, s - dy));
	};
	// a 45° screen: the square screen plus its middles
	return deg45 ? Math.min(near(px, py), near(px - s / 2, py - s / 2)) : near(px, py);
}

/** lines across the normal (p, q), one every k/|(p, q)| px */
function lineDist(x: number, y: number, p: number, q: number, k: number) {
	const f = frac((p * (x + 0.5) + q * (y + 0.5)) / k);
	return Math.min(f, 1 - f) * (k / Math.hypot(p, q));
}

// ---- grains ----

const G = {
	riso: grain('stencil', 'Stencil-print grain', (x, y) => {
		const dense = fbm(x, y, N, 8, 3, 0.5, 3);
		return white(x, y, 5) > 0.15 + (1 - dense) * 0.55 ? 1 : 0;
	}),
	risoChunky: grain(
		'stencil-chunky',
		'Chunky stencil-print grain',
		(x, y) => (white(Math.floor(x / 2), Math.floor(y / 2), 7) > 0.25 + 0.4 * (1 - fbm(x, y, N, 4, 2, 0.5, 9)) ? 1 : 0.1)
	),
	misDots: grain('misregistered-dots', 'Misregistered dots', (x, y) =>
		Math.max(edge(screen(x, y, N / 20, true), 3.4), 0.5 * edge(screen(x, y, N / 20, true, 3.5, 2), 3.4))
	),
	misLines: grain('misregistered-lines', 'Misregistered lines', (x, y) =>
		Math.max(edge(lineDist(x, y, 1, 1, 8), 0.9), 0.45 * edge(lineDist(x + 2, y, 1, 1, 8), 0.9))
	),
	letterpress: grain('letterpress', 'Letterpress ink', (x, y) => {
		const starve = fbm(x, y, N, 16, 4, 0.55, 11) + (white(x, y, 13) - 0.5) * 0.25;
		return levels(starve, 0.4, 0.48);
	}),
	newsprint: grain('newsprint', 'Newsprint dots', (x, y) => {
		// a coarse 45° screen whose dots bleed unevenly into cheap paper
		const r = 2.2 + 1.2 * (value(x, y, N, 32, 17) - 0.5) + 0.6 * (fbm(x, y, N, 4, 2, 0.5, 19) - 0.5);
		return edge(screen(x, y, 8, true), r) * (white(x, y, 21) > 0.08 ? 1 : 0.3);
	}),
	pulp: grain('pulp-dots', 'Pulp comic dots', (x, y) => {
		const d = screen(x, y, 256 / 24);
		return edge(d, 3.4) * (0.55 + 0.45 * levels(fbm(x, y, N, 16, 2, 0.5, 23), 0.3, 0.6));
	}),
	photocopy: grain('photocopy', 'Photocopy toner', (x, y) => {
		const streak = white(0, Math.floor(y / 2), 27);
		const lineOut = streak > 0.8 ? 0 : 1;
		const speck = white(x, y, 29) > 0.93 ? 0 : 1;
		const blotch = fbm(x, y, N, 16, 3, 0.5, 31) < 0.4 ? 0 : 1;
		return lineOut * speck * blotch;
	}),
	tonerGrey: grain('toner-grey', 'Toner grey', (x, y) => {
		const t = white(x, y, 33) * 0.7 + fbm(x, y, N, 32, 2, 0.5, 35) * 0.3;
		return t > 0.52 ? 1 : 0;
	}),
	rosette: grain('rosette', 'Offset rosette', (x, y) =>
		Math.max(edge(screen(x, y, 8), 1.9), edge(screen(x, y, 8, true, 2, 0), 1.4))
	),
	mezzotint: grain('mezzotint', 'Mezzotint', (x, y) => {
		const v = 1 - Math.abs(fbm(x, y, N, 64, 2, 0.6, 37) * 2 - 1);
		return levels(v, 0.72, 0.86);
	}),
	linocut: marks('linocut', 'Linocut gouges', 1, (_put, seg) => {
		const r = rng(41);
		for (let i = 0; i < 420; i++) {
			const [x, y] = [r() * N, r() * N];
			const a = (r() - 0.5) * 0.8;
			const len = 6 + r() * 16;
			seg(x, y, x + Math.cos(a) * len, y + Math.sin(a) * len, 1 + r() * 1.5, 0);
		}
	}),
	woodblock: grain('woodblock', 'Woodblock grain', (x, y) => {
		const w = fbm(x, y, N, 4, 3, 0.5, 43);
		const s = Math.sin((x / N) * Math.PI * 2 * 18 + w * 10);
		return s > 0.45 ? 0 : 1 - 0.25 * levels(fbm(x, y, N, 32, 2, 0.5, 47), 0.3, 0.7);
	}),
	drybrush: grain('drybrush-board', 'Dry-brush board', (x, y) => levels(fbm(x, y * 12, N, 8, 3, 0.55, 53), 0.4, 0.58)),
	flecks: marks('atomic-flecks', 'Atomic flecks', 0, (_put, seg) => {
		const r = rng(59);
		for (let i = 0; i < 1000; i++) {
			const [x, y] = [r() * N, r() * N];
			const a = r() * Math.PI;
			const len = 1.5 + r() * 4;
			seg(x, y, x + Math.cos(a) * len, y + Math.sin(a) * len, 0.7 + r() * 0.4, 1);
		}
	}),
	sponge: grain('sponge-print', 'Sponge print', (x, y) => {
		const w = worley(x, y, N, 20, 61);
		const n = fbm(x, y, N, 8, 2, 0.5, 67);
		return w > 0.28 + (0.5 - n) * 0.3 ? 1 : 0;
	}),
	fax: grain('fax-scanlines', 'Fax scan lines', (x, y) => {
		const row = Math.floor(y / 3);
		const on = (y % 3) < 2 ? 1 : 0.25;
		const drop = value(x, row * 3, N, 32, 71 + (row % 7)) < 0.25 ? 0.2 : 1;
		return on * drop;
	}),
	gravure: grain('gravure', 'Gravure cells', (x, y) => {
		// square ink cells in a grid, each a little cone, so pressure fills them in
		const [fx, fy] = [(x % 6) + 0.5 - 3, (y % 6) + 0.5 - 3];
		return clamp01(1 - Math.max(Math.abs(fx), Math.abs(fy)) / 3.2);
	}),
	ribbon: grain('typewriter-ribbon', 'Typewriter ribbon', (x, y) => {
		const weave = 0.5 + 0.25 * (Math.sin((x / 2) * Math.PI) + Math.sin((y / 2) * Math.PI));
		return clamp01(weave * 0.5 + fbm(x, y, N, 16, 3, 0.5, 73) * 0.9 - 0.15);
	}),
	kraft: marks('kraft-fibre', 'Kraft fibre', 1, (_put, seg) => {
		const r = rng(79);
		for (let i = 0; i < 2600; i++) {
			const [x, y] = [r() * N, r() * N];
			const a = r() * Math.PI;
			const len = 3 + r() * 10;
			seg(x, y, x + Math.cos(a) * len, y + Math.sin(a) * len, 0.7, r() * 0.2);
		}
	}),
	faded: grain('faded-poster', 'Faded poster dots', (x, y) => {
		const fade = levels(fbm(x, y, N, 3, 3, 0.5, 83), 0.3, 0.7);
		const r = 0.6 + 2.6 * fade;
		return edge(screen(x, y, 256 / 40, true), r) * (white(x, y, 89) > 0.04 ? 1 : 0);
	}),
	squeegee: grain('squeegee', 'Squeegee streaks', (x, y) => {
		const s = fbm(x * 8, y, N, 4, 3, 0.5, 97);
		return levels(s, 0.4, 0.6);
	}),
	carbon: grain('carbon-smudge', 'Carbon smudge', (x, y) => {
		const s = fbm(x, y * 4, N, 6, 4, 0.6, 101);
		return levels(s, 0.25, 0.7) * (0.75 + 0.25 * white(x, y, 103));
	})
};

/** a round dab with a ragged edge and ink-starved holes, like a worn rubber stamp */
const T = {
	worn: tip('worn-round', 'Worn round', (u, v) => {
		const d = Math.hypot(u, v);
		const a = Math.atan2(v, u);
		const rim = 0.86 + 0.06 * Math.sin(a * 7 + 1) + 0.04 * Math.sin(a * 17);
		const holes = fbm((u + 1) * 64, (v + 1) * 64, 128, 8, 3, 0.5, 107) > 0.62 ? 0.15 : 1;
		return d < rim ? holes : 0;
	}),
	roller: tip('ink-roller', 'Ink roller', (u, v) => {
		// a squared-off band with streaks along it (left–right runs along the stroke)
		if (Math.abs(v) > 0.9 || Math.abs(u) > 0.5) return 0;
		return value(0, (v + 1) * 64, 128, 40, 109) > 0.3 ? 1 : 0.2;
	}),
	screenEdge: shapeTip(
		'screen-edge',
		'Screen-print square',
		polar((a) => {
			// a square with a slightly ragged edge
			const c = Math.min(1 / Math.abs(Math.cos(a)), 1 / Math.abs(Math.sin(a))) * 0.66;
			return Math.min(0.95, c) * (1 + 0.03 * Math.sin(a * 23) + 0.02 * Math.sin(a * 41));
		})
	)
};

// ---- brushes ----

type Opts = Partial<Omit<Spec, 'pack' | 'slug' | 'name' | 'description'>> & { scale?: number; strength?: number };

/** flat printed ink: a crisp fill showing its grain */
function ink(slug: string, name: string, description: string, g: string | null, o: Opts = {}) {
	const { scale = 1, strength = 1, ...rest } = o;
	return brush({
		pack: P,
		slug,
		name,
		description,
		size: 16,
		hardness: 0.88,
		opacity: 1,
		spacing: 3,
		...rest,
		texture: { ...(g ? { grain: g, grainScale: scale, grainStrength: strength } : {}), ...rest.texture }
	});
}
const shader = (slug: string, name: string, description: string, g: string, o: Opts = {}) =>
	ink(slug, name, description, g, { base: 'soft', size: 24, ...o });

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Retro print',
		description: 'Stencil-print grain, misregistered screens, letterpress, newsprint, photocopy toner, offset rosettes and mid-century textures.',
		textures,
		brushes: [
			ink('stencil-fill', 'Stencil-print ink fill', 'Flat stencil-duplicator ink with its uneven, speckled grain.', G.riso),
			shader('stencil-shader', 'Stencil-print grain shader', 'Soft stencil-print grain that builds up in speckles, for printed-looking gradients.', G.riso, { scale: 0.8 }),
			ink('stencil-chunky', 'Chunky stencil-print fill', 'A coarser, blotchier stencil-print grain, like a worn drum.', G.risoChunky, { scale: 1.5 }),
			ink('stencil-overprint', 'Stencil-print overprint', 'See-through stencil-print ink: where strokes cross they print darker, like two passes.', G.riso, {
				opacity: 0.55,
				scale: 1.3
			}),
			ink('misregistered-dots', 'Misregistered dot print', 'A dot screen printed twice a touch out of line, for an off-register look.', G.misDots),
			ink('misregistered-lines', 'Misregistered line print', 'Line screen with a faint, shifted second pass.', G.misLines),
			ink('letterpress', 'Letterpress ink', 'Solid ink that starves in patches, like a letterpress print.', G.letterpress),
			ink('letterpress-stamp', 'Worn stamp dabs', 'Ragged, hole-pitted round dabs, like an old rubber stamp.', null, {
				size: 10,
				spacing: 0.7,
				scatter: 0.9,
				sizeRandom: 0.5,
				spin: true,
				texture: { tip: T.worn }
			}),
			ink('ink-roller', 'Ink roller', 'A broad brayer stroke streaked with ink: for linocut backgrounds.', null, {
				size: 18,
				follow: true,
				angle: 90,
				ratio: 3,
				hardness: 1,
				spacing: 3.5,
				texture: { grain: G.drybrush, grainScale: 0.7, grainStrength: 0.7 }
			}),
			ink('newsprint', 'Newsprint dots', 'A coarse dot screen bleeding into cheap paper, like an old newspaper.', G.newsprint),
			ink('pulp-dots', 'Pulp comic dots', 'Big, round, blotchy dots printed on rough paper, like a vintage comic.', G.pulp, { size: 20 }),
			ink('photocopy', 'Photocopy fill', 'Solid toner black broken by specks, blotches and copier streaks.', G.photocopy),
			shader('toner-grey', 'Toner grey shader', 'The gritty grey of a photocopied photo.', G.tonerGrey),
			brush({
				pack: P,
				slug: 'toner-specks',
				name: 'Toner specks',
				description: 'Stray toner specks flung around the line, the dirt of a cheap copy.',
				size: 1.1,
				sizeRandom: 0.7,
				hardness: 1,
				opacity: 1,
				spacing: 0.5,
				scatter: 9
			}),
			ink('rosette', 'Offset rosette', 'Two dot screens at different angles, the rosette of colour offset print.', G.rosette),
			shader('mezzotint', 'Mezzotint shader', 'Worm-like mezzotint grain that builds into soft tone.', G.mezzotint),
			ink('linocut', 'Linocut fill', 'Solid ink nicked by white gouge marks, like a carved lino block.', G.linocut),
			ink('woodblock', 'Woodblock print', 'Ink that shows the wood’s grain in pale lines, like a woodcut.', G.woodblock, { size: 18 }),
			ink('drybrush-board', 'Dry-brush board', 'Streaky dry-brush ink on board, a mid-century illustration texture.', G.drybrush),
			ink('atomic-flecks', 'Atomic flecks', 'Short scattered dashes, the fleck pattern of 50s laminate and fabric.', G.flecks),
			ink('sponge-print', 'Sponge print', 'Ink dabbed on with a sponge: open, cellular texture.', G.sponge),
			ink('fax-scanlines', 'Fax scan lines', 'Ink broken into thin scan lines with dropouts, like an old fax.', G.fax),
			shader('gravure', 'Gravure shader', 'A grid of tiny ink cells that fill in as you press, like photogravure.', G.gravure, { scale: 1 }),
			brush({
				pack: P,
				slug: 'typewriter-ribbon',
				name: 'Typewriter ribbon ink',
				description: 'Faded, mottled ink with a faint cloth weave, like a typewriter ribbon.',
				base: 'pencil',
				size: 5,
				opacity: 0.9,
				texture: { grain: G.ribbon, grainScale: 1.5, grainStrength: 1 }
			}),
			ink('kraft-print', 'Kraft paper print', 'Ink that skips over pale fibres, like a print on brown kraft paper.', G.kraft),
			ink('faded-poster', 'Faded poster dots', 'Fine dots that fade in and out in patches, like a sun-bleached poster.', G.faded, { size: 20 }),
			ink('squeegee', 'Squeegee pull', 'Streaky screen-print ink pulled across with a squeegee.', G.squeegee, { ratio: 3, angle: 90 }),
			ink('screen-print-block', 'Screen-print block', 'Square-ended blocks with a slightly ragged edge, like a screen-printed shape.', null, {
				size: 12,
				follow: true,
				angle: 0,
				spacing: 5,
				texture: { tip: T.screenEdge, grain: G.squeegee, grainScale: 1, grainStrength: 0.9 }
			}),
			shader('carbon-smudge', 'Carbon smudge', 'Soft, streaked carbon-paper smudges.', G.carbon, { scale: 1 }),
			brush({
				pack: P,
				slug: 'litho-crayon',
				name: 'Litho crayon',
				description: 'A greasy lithographic crayon that skips over the stone’s grain.',
				base: 'pencil',
				size: 7,
				opacity: 0.85,
				texture: { grain: G.letterpress, grainScale: 0.5, grainStrength: 0.9 }
			})
		]
	}
];
