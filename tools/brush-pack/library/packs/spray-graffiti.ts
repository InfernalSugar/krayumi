/**
 * Spray & graffiti: spray cans with fat, skinny and fan caps, overspray and mist, drips,
 * stencil-edged spray, splatter, chalk spray, airbrushed fades and tag markers.
 */
import { brush, type PackDef, type Spec, type TextureDef } from '../recipes.ts';
import { clamp01, drawField, rng } from '../raster.ts';
import { fbm, levels, value, white, worley } from '../noise.ts';

const P = 'spray-graffiti';
const textures: TextureDef[] = [];
const N = 256;

function grain(slug: string, name: string, f: (x: number, y: number) => number) {
	const id = `${P}-${slug}`;
	textures.push({ id, name: `${name} (spray)`, kind: 'grain', size: N, draw: () => drawField(f, N) });
	return id;
}

/** a tip from a field over u, v in −1…1 (v pointing down) */
function tip(slug: string, name: string, f: (u: number, v: number) => number, size = 128) {
	const id = `${P}-${slug}`;
	textures.push({
		id,
		name: `${name} (spray)`,
		kind: 'tip',
		size,
		draw: () => drawField((x, y) => f(((x + 0.5) / size) * 2 - 1, ((y + 0.5) / size) * 2 - 1), size)
	});
	return id;
}

/** a tip made of dots dropped at random (u, v in −1…1) */
function dotsTip(slug: string, name: string, place: (r: () => number, dot: (u: number, v: number, rad: number) => void) => void) {
	const id = `${P}-${slug}`;
	const S = 128;
	textures.push({
		id,
		name: `${name} (spray)`,
		kind: 'tip',
		size: S,
		draw: () => {
			const a = new Float32Array(S * S);
			const dot = (u: number, v: number, rad: number) => {
				const [cx, cy, r] = [((u + 1) / 2) * S, ((v + 1) / 2) * S, (rad / 2) * S];
				for (let y = Math.max(0, Math.floor(cy - r - 2)); y <= Math.min(S - 1, cy + r + 2); y++)
					for (let x = Math.max(0, Math.floor(cx - r - 2)); x <= Math.min(S - 1, cx + r + 2); x++) {
						const c = clamp01(r - Math.hypot(x + 0.5 - cx, y + 0.5 - cy) + 0.5);
						a[y * S + x] = Math.max(a[y * S + x], c);
					}
			};
			place(rng(seedOf(slug)), dot);
			return Uint8Array.from(a, (v) => Math.round(clamp01(v) * 255));
		}
	});
	return id;
}
const seedOf = (s: string) => [...s].reduce((h, c) => (h * 31 + c.charCodeAt(0)) >>> 0, 7);

/**
 * A drip hanging from a flat top (where it leaves the paint line): the top flares out and
 * merges, the stem tapers down to one round bead at the end.
 */
function drip(u: number, v: number, top: number, bottom: number, w: number, bead: number) {
	if (v < top || v > bottom + bead) return 0;
	const t = clamp01((v - top) / (bottom - top));
	const fillet = 0.1;
	const flare = v < top + fillet ? w * 0.35 * (1 - (v - top) / fillet) ** 2 : 0;
	const half = w * (1 - 0.5 * t) + flare + 0.01 * Math.sin(v * 23);
	const inLine = Math.abs(u) < half && v <= bottom ? 1 : 0;
	const inBead = Math.hypot(u, v - bottom) < bead ? 1 : 0;
	return Math.max(inLine, inBead);
}

// ---- grains ----

const G = {
	speckFine: grain('speck-fine', 'Fine spray speckle', (x, y) => (white(x, y, 3) > 0.5 - 0.2 * (fbm(x, y, N, 32, 2, 0.5, 5) - 0.5) ? 1 : 0)),
	speckCoarse: (() => {
		const id = `${P}-speck-coarse`;
		textures.push({
			id,
			name: 'Coarse spray speckle (spray)',
			kind: 'grain',
			size: N,
			draw: () => {
				const a = new Float32Array(N * N);
				const r = rng(9);
				for (let i = 0; i < 5200; i++) {
					const [cx, cy, rad] = [r() * N, r() * N, 0.5 + r() ** 2 * 1.4];
					for (let y = Math.floor(cy - 3); y <= cy + 3; y++)
						for (let x = Math.floor(cx - 3); x <= cx + 3; x++) {
							const c = clamp01(rad - Math.hypot(x + 0.5 - cx, y + 0.5 - cy) + 0.5);
							const i2 = (((y % N) + N) % N) * N + (((x % N) + N) % N);
							a[i2] = Math.max(a[i2], c);
						}
				}
				return Uint8Array.from(a, (v) => Math.round(v * 255));
			}
		});
		return id;
	})(),
	mist: grain('mist', 'Mist', (x, y) => clamp01(0.35 + 0.65 * white(x, y, 11) * (0.6 + 0.8 * fbm(x, y, N, 8, 3, 0.5, 13)))),
	chalk: grain('chalk', 'Chalk spray', (x, y) => levels(fbm(x, y, N, 64, 2, 0.5, 17) * 0.6 + white(x, y, 19) * 0.4, 0.45, 0.6)),
	wall: grain('rough-wall', 'Rough wall', (x, y) => {
		const pits = worley(x, y, N, 24, 23) < 0.18 ? 0.1 : 1;
		const rough = levels(fbm(x, y, N, 16, 4, 0.55, 29), 0.3, 0.6);
		return pits * (0.25 + 0.75 * rough);
	}),
	streak: grain('mop-streak', 'Mop streaks', (x, y) => 0.4 + 0.6 * levels(value(x * 1, y, N, 64, 31) * 0.5 + fbm(x, y, N, 16, 2, 0.5, 37) * 0.5, 0.3, 0.7)),
	brick: grain('brick-wall', 'Brick wall', (x, y) => {
		// 32 × 16 bricks with mortar, each brick its own roughness
		const row = Math.floor(y / 16);
		const xx = x + (row % 2) * 16;
		const [fx, fy] = [((xx % 32) + 32) % 32, y % 16];
		const mortar = fx < 2 || fy < 2 ? 0.15 : 1;
		return mortar * (0.55 + 0.45 * levels(fbm(x, y, N, 32, 2, 0.5, 41), 0.25, 0.75));
	})
};

// ---- tips ----

const T = {
	drip: tip('drip', 'Drip', (u, v) => drip(u, v, -0.4, 0.62, 0.18, 0.2)),
	longDrip: tip('long-drip', 'Long drip', (u, v) => Math.max(drip(u - 0.25, v, -0.8, 0.78, 0.09, 0.13), drip(u + 0.3, v, -0.8, 0.15, 0.07, 0.1))),
	dripMop: tip('drip-mop', 'Dripping blob', (u, v) =>
		Math.max(Math.hypot(u / 0.75, (v + 0.45) / 0.2) < 1 ? 1 : 0, drip(u + 0.05, v, -0.45, 0.78, 0.07, 0.11))
	),
	stencil: dotsTip('stencil-edge', 'Stencil edge', (r, dot) => {
		// a hard straight edge along the top, the spray thinning away from it
		for (let i = 0; i < 1600; i++) {
			const u = r() * 1.9 - 0.95;
			const v = -0.02 + -Math.log(1 - r() * 0.98) * 0.32;
			if (v > 0.95 || Math.hypot(u, v) > 0.97) continue;
			const rad = 0.012 + r() * 0.018;
			if (v - rad < -0.02) continue;
			dot(u, v, rad);
		}
	}),
	burst: dotsTip('spray-burst', 'Spray burst', (r, dot) => {
		// a clumpy spray: dense in the middle, specks flung out
		for (let i = 0; i < 900; i++) {
			const a = r() * Math.PI * 2;
			const d = Math.sqrt(-Math.log(1 - r() * 0.99)) * 0.35;
			if (d > 0.93) continue;
			dot(Math.cos(a) * d, Math.sin(a) * d, 0.012 + r() ** 3 * 0.05);
		}
	})
};

// ---- brushes ----

type Opts = Partial<Omit<Spec, 'pack' | 'slug' | 'name' | 'description'>> & { scale?: number; strength?: number };

/** a spray can: a soft dab that builds up, broken into speckle by its grain */
function can(slug: string, name: string, description: string, g: string | null, o: Opts = {}) {
	const { scale = 1, strength = 1, ...rest } = o;
	return brush({
		pack: P,
		slug,
		name,
		description,
		base: 'soft',
		size: 20,
		spacing: 3,
		opacity: 1,
		...rest,
		texture: { ...(g ? { grain: g, grainScale: scale, grainStrength: strength } : {}), ...rest.texture }
	});
}

/** particles: little dots thrown out around the line */
function particles(slug: string, name: string, description: string, o: Opts) {
	return brush({ pack: P, slug, name, description, base: 'spray', hardness: 0.9, opacity: 1, ...o });
}

/** a hard marker */
function marker(slug: string, name: string, description: string, o: Opts) {
	return brush({ pack: P, slug, name, description, hardness: 0.95, opacity: 1, spacing: 4, smoothing: 1, ...o });
}

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Spray & graffiti',
		description: 'Spray cans with fat, skinny and fan caps, overspray, mist, drips, stencil edges, splatter and tag markers.',
		textures,
		brushes: [
			can('fat-cap', 'Fat cap spray', 'A wide spray can: dense in the middle, speckled at the edges. Fills big letters fast.', G.speckFine, {
				size: 24,
				strength: 0.85
			}),
			can('medium-cap', 'Medium cap spray', 'An everyday spray line, soft and speckled at its edges.', G.speckFine, { size: 14, strength: 0.75 }),
			can('skinny-cap', 'Skinny cap spray', 'A thin, sharp spray line for outlines and details.', G.speckFine, {
				size: 6,
				hardness: 0.35,
				strength: 0.9,
				spacing: 3.5
			}),
			can('fan-cap', 'Fan cap spray', 'A flat, wide spray that is thin across the stroke, for sweeping fills.', G.speckFine, {
				size: 24,
				ratio: 5,
				follow: true,
				angle: 90,
				scale: 1.7,
				strength: 0.9
			}),
			can('coarse-cap', 'Coarse cap spray', 'A sputtering spray of bigger droplets, like a cheap or nearly empty can.', G.speckCoarse, { size: 22 }),
			can('overspray', 'Overspray haze', 'A faint, wide speckled haze to go round a sprayed shape.', G.speckFine, {
				size: 26,
				opacity: 0.45,
				strength: 0.95,
				scale: 1.4
			}),
			can('mist', 'Spray mist', 'A soft, even mist that builds up slowly, for glows and fades.', G.mist, { size: 26, opacity: 0.45, strength: 0.8 }),
			can('graffiti-fade', 'Graffiti fade', 'A gentle airbrushed fade: nearly clear at light pressure, for blends between colours.', G.speckFine, {
				size: 26,
				opacity: 0.8,
				opacityPressure: 1,
				strength: 0.45
			}),
			can('fading-spray', 'Running-out spray', 'Strong at the start of each stroke, sputtering out as the can runs dry.', G.speckCoarse, {
				size: 18,
				set: { opaque: [1, { stroke: [[0, 0], [0.4, -0.2], [1, -0.95]] }], stroke_duration_logarithmic: [3.2] }
			}),
			can('chalk-spray', 'Chalk spray', 'Matte, chalky spray paint that catches like temporary chalk paint.', G.chalk, { size: 18, scale: 0.8 }),
			can('wall-spray', 'Rough wall spray', 'Spray paint on rough render: pits and bumps show through.', G.wall, { size: 24 }),
			can('brick-spray', 'Brick wall spray', 'Spray paint on a brick wall: the mortar lines stay pale.', G.brick, { size: 24 }),
			can('stencil-fill', 'Stencil fill', 'Hard-edged speckled spray, as if sprayed through a cut stencil.', G.speckFine, {
				base: 'round',
				size: 14,
				hardness: 0.97,
				strength: 0.6
			}),
			brush({
				pack: P,
				slug: 'stencil-edge',
				name: 'Stencil edge spray',
				description: 'Spray with one crisp edge along your stroke that thins away on the other side, like a stencil’s rim.',
				size: 16,
				hardness: 1,
				opacity: 1,
				followFull: true,
				angle: 0,
				spacing: 3,
				texture: { tip: T.stencil }
			}),
			brush({
				pack: P,
				slug: 'spray-burst',
				name: 'Spray burst',
				description: 'Clumpy bursts of droplets, for quick sprayed texture and dirty fills.',
				size: 14,
				hardness: 1,
				opacity: 1,
				spin: true,
				spacing: 1.2,
				texture: { tip: T.burst }
			}),
			particles('particle-spray', 'Particle spray', 'A cloud of fine separate droplets around the line.', { size: 1, scatter: 14 }),
			particles('droplet-spray', 'Droplet spray', 'Fewer, bigger droplets of many sizes, a coarse hand spray.', {
				size: 1.8,
				sizeRandom: 0.8,
				scatter: 7,
				spacing: 0.5
			}),
			particles('dust-spray', 'Overspray dust', 'A wide, thin dust of tiny specks, the drift around a spray job.', {
				size: 0.8,
				scatter: 28,
				opacity: 0.8
			}),
			brush({
				pack: P,
				slug: 'splatter',
				name: 'Splatter spray',
				description: 'Splats and blobs flung off the can, every one turned and sized at random.',
				size: 6,
				sizeRandom: 0.8,
				hardness: 1,
				opacity: 1,
				scatter: 3,
				spacing: 0.35,
				spin: true,
				texture: { tip: 'tip-stamp-splat' }
			}),
			brush({
				pack: P,
				slug: 'nozzle-spit',
				name: 'Nozzle spit',
				description: 'The blobs a clogged nozzle spits: a few big drops among small ones.',
				size: 2.5,
				hardness: 1,
				opacity: 1,
				scatter: 4,
				spacing: 0.25,
				set: { radius_logarithmic: [Math.log(2.5), { random: [[0, -1], [0.85, 0], [1, 1.1]] }], opaque_linearize: [0] }
			}),
			brush({
				pack: P,
				slug: 'drips',
				name: 'Spray can drips',
				description: 'Runs of paint hanging straight down from your stroke, each its own length.',
				size: 14,
				sizeRandom: 0.7,
				hardness: 1,
				opacity: 1,
				spacing: 1.2,
				scatter: 0.6,
				texture: { tip: T.drip }
			}),
			brush({
				pack: P,
				slug: 'long-drips',
				name: 'Long runs',
				description: 'Long, thin runs of paint that dribble a long way down.',
				size: 18,
				sizeRandom: 0.4,
				hardness: 1,
				opacity: 1,
				spacing: 0.8,
				scatter: 0.5,
				texture: { tip: T.longDrip }
			}),
			brush({
				pack: P,
				slug: 'dripping-mop',
				name: 'Dripping mop',
				description: 'A juicy mop marker whose ink pools into beads and drips below the line.',
				size: 10,
				sizeRandom: 0.35,
				hardness: 1,
				opacity: 1,
				spacing: 2.4,
				texture: { tip: T.dripMop }
			}),
			marker('tag-marker', 'Rough wall tag marker', 'A fat paint marker dragged over rough render: the pits and bumps stay bare.', { size: 8, hardness: 0.8, texture: { grain: G.wall, grainScale: 1.6, grainStrength: 1 } }),
			marker('chisel-tag', 'Chisel tag marker', 'A broad flat chisel marker with a dry, chalky lay-down, for blocky handstyles.', {
				size: 8,
				ratio: 6,
				angle: 0,
				opacity: 0.9,
				texture: { grain: G.chalk, grainScale: 1.2, grainStrength: 0.9 }
			}),
			marker('mop-marker', 'Mop marker', 'A squeezy mop marker: wide, wet and streaky.', {
				size: 10,
				opacity: 0.85,
				hardness: 0.85,
				texture: { grain: G.streak, grainScale: 1, grainStrength: 0.6 }
			}),
			marker('paint-pen', 'Graffiti paint pen', 'A metallic paint pen whose ink is full of flecks, for chrome outlines and shines.', { size: 3, hardness: 0.75, smoothing: 1.5, texture: { grain: G.speckCoarse, grainScale: 0.8, grainStrength: 0.95 } }),
			can('needle-cap', 'Needle cap spray', 'A very thin, soft-edged spray line for fine details and flares.', G.speckFine, {
				size: 3,
				hardness: 0.2,
				strength: 0.6,
				opacity: 1,
				spacing: 3.5
			}),
			can('speckle-cap', 'Speckle cap spray', 'A spray that leaves big flecks, for stone effects and texture fills.', G.speckCoarse, {
				size: 20,
				scale: 2.2,
				strength: 1
			}),
			can('glow-spray', 'Hot spot spray', 'A smooth, dense airbrush spot with no grain, for glows, shines and light bursts.', null, {
				size: 14,
				hardness: 0.3,
				opacity: 1
			})
		]
	}
];
