// packs/fire-smoke-light.ts: flames, embers, smoke, steam, glows, rays, bokeh and neon.
import { brush, stamp, type PackDef, type Spec } from '../recipes.ts';
import { clamp01, drawField, drawShape, polyline, rng, smooth, taper, curve } from '../raster.ts';
import { fbm } from '../noise.ts';

const P = 'fire-smoke-light';
const b = (s: Omit<Spec, 'pack'>) => brush({ pack: P, ...s });
const uv = (x: number, y: number, n: number) => [(x / n) * 2 - 1, (y / n) * 2 - 1];

// ---- pictures ----

/** how far inside a flame tongue (u, v) is, 0 outside … 1 in the middle; it points up (−v) */
function tongue(u: number, v: number, lean = 0.12, w0 = 0.55) {
	if (v < -0.95 || v > 0.9) return 0;
	const t = (v + 0.95) / 1.85; // 0 at the tip … 1 at the base
	const cx = lean * Math.sin(3.2 * (1 - t)) * (1 - t);
	const hw = (1 + 0.12 * Math.sin(t * 17 + lean * 9)) * (t > 0.75 ? w0 * Math.sqrt(Math.max(0, 1 - ((t - 0.75) / 0.25) ** 2)) : w0 * (t / 0.75) ** 1.4);
	if (hw <= 0) return 0;
	return clamp01(1 - Math.abs(u - cx) / hw);
}

const flameTip = () =>
	drawField((x, y) => {
		const [u, v] = uv(x, y, 128);
		// a tall middle tongue and two taller side tongues leaning out from a tapered base
		const up = (0.85 - v) / 1.25; // 0 at the base … 1 near the top
		const cr = 0.24 + 0.26 * up * up;
		const cl = -0.22 - 0.3 * up * up;
		const k0 = Math.max(
			tongue(u / 0.66, v, 0.25, 0.6),
			tongue((u - cr) / 0.36, (v - 0.12) / 0.74, -0.15, 0.55),
			tongue((u - cl) / 0.32, (v - 0.22) / 0.66, 0.15, 0.55)
		);
		// the base narrows to a rounded point where the fire sits
		const base = v > 0.35 ? smooth(0, 0.08, 0.62 - (v - 0.35) * 0.9 - Math.abs(u)) : 1;
		const k = k0 * base;
		return k > 0 ? smooth(0, 0.18, k) * (0.65 + 0.35 * smooth(0, 0.7, (v + 0.95) / 1.85)) : 0;
	}, 128);

/** a flame lying along x, pointing forward (for strokes that drag fire) */
const lickTip = () =>
	drawField((x, y) => {
		const [u, v] = uv(x, y, 128);
		const k = tongue(v * 1.4, -u, 0.2, 0.5);
		return k > 0 ? smooth(0, 0.2, k) * (0.6 + 0.4 * smooth(0, 0.6, (-u + 0.95) / 1.85)) : 0;
	}, 128);

/** three tongues of fire together, one tall */
const blazeTip = () =>
	drawField((x, y) => {
		const [u, v] = uv(x, y, 128);
		const a = tongue((u + 0.42) / 0.5, (v - 0.32) / 0.65, -0.2);
		const c = tongue((u - 0.45) / 0.45, (v - 0.4) / 0.58, 0.25);
		const m = tongue(u / 0.6, v, 0.15);
		const k = Math.max(a, c, m);
		return k > 0 ? smooth(0, 0.15, k) * 0.9 : 0;
	}, 128);

/** a candle flame with its wick, for stamping */
const candleTip = () =>
	drawField((x, y) => {
		const [u, v] = uv(x, y, 128);
		const k = tongue(u / 0.6, (v + 0.1) / 0.85, 0.05, 0.5);
		const flame = k > 0 ? smooth(0, 0.25, k) * (0.55 + 0.45 * smooth(0.3, 0, k)) : 0;
		const wick = Math.abs(u) < 0.035 && v > 0.55 && v < 0.88 ? 1 : 0;
		return Math.max(flame, wick);
	}, 128);

/** an ember: a glowing dot, hot in the middle */
const emberTip = () =>
	drawField((x, y) => {
		const [u, v] = uv(x, y, 64);
		const d2 = u * u + v * v;
		return Math.max(Math.exp(-d2 * 14), 0.35 * Math.exp(-d2 * 3)) * (1 - smooth(0.85, 1, Math.sqrt(d2)));
	}, 64);

/** a spark: a thin trail behind a bright head (along x, the head ahead) */
const sparkTip = () =>
	drawField((x, y) => {
		const [u, v] = uv(x, y, 96);
		const head = Math.exp(-((u - 0.7) ** 2 + v * v) * 120);
		const t = clamp01((u + 0.95) / 1.65);
		const trail = u < 0.7 ? Math.exp(-(v * v) / (0.0006 + 0.004 * t)) * t : 0;
		return Math.max(head, trail);
	}, 96);

/** a jagged bolt of electricity along x, with a branch */
function arcTip() {
	const r = rng(17);
	const pts = Array.from({ length: 11 }, (_, i) => [-0.95 + i * 0.19, i === 0 || i === 10 ? 0 : (r() - 0.5) * 0.55]);
	const br = [pts[4], [pts[4][0] + 0.2, pts[4][1] + 0.3], [pts[4][0] + 0.35, pts[4][1] + 0.55]];
	return drawShape((u, v) => polyline(pts, 0.045)(u, v) || polyline(br, 0.025)(u, v), 128);
}

/** a flake of ash: a ragged, pale chip */
function ashTip() {
	const r = rng(29);
	const pts = Array.from({ length: 9 }, (_, i) => {
		const a = (i / 9) * Math.PI * 2;
		const rr = 0.45 + r() * 0.45;
		return [Math.cos(a) * rr, Math.sin(a) * rr * 0.7];
	});
	const f = drawShape((u, v) => {
		let inside = false;
		for (let i = 0, j = pts.length - 1; i < pts.length; j = i++) {
			const [xi, yi] = pts[i];
			const [xj, yj] = pts[j];
			if (yi > v !== yj > v && u < ((xj - xi) * (v - yi)) / (yj - yi) + xi) inside = !inside;
		}
		return inside;
	}, 64);
	return f.map((p, i) => Math.round(p * (0.55 + 0.45 * fbm(i % 64, Math.floor(i / 64), 64, 4, 3, 0.5, 3))));
}

/** a puff of smoke: a lumpy, soft-edged cloud */
const puffTip = () =>
	drawField((x, y) => {
		const [u, v] = uv(x, y, 128);
		const d = Math.hypot(u, v);
		const n = fbm(x, y, 128, 4, 4, 0.55, 21);
		return smooth(0.3, 0.75, n + 0.45 - d * 0.75) * (1 - smooth(0.7, 0.98, d)) * 0.85;
	}, 128);

/** a curl of steam rising: an S of soft threads, upright */
const curlTip = () => {
	const pts = curve([0.1, 0.9], [0.7, 0.2], [-0.1, -0.1], 12).concat(curve([-0.1, -0.1], [-0.7, -0.5], [0.15, -0.9], 12).slice(1));
	return drawShape(taper(pts, 0.11, 0.02), 128).map((p) => Math.round(p * 0.75));
};

/** a bokeh disc: flat, faint, a little brighter at its rim */
const discTip = () =>
	drawField((x, y) => {
		const d = Math.hypot(...uv(x, y, 96));
		return (0.55 + 0.4 * smooth(0.7, 0.88, d)) * (1 - smooth(0.88, 0.94, d));
	}, 96);

/** a six-sided bokeh (a camera's iris) */
const hexTip = () =>
	drawField((x, y) => {
		const [u, v] = uv(x, y, 96);
		const q = Math.max(Math.abs(u) * 0.866 + Math.abs(v) * 0.5, Math.abs(v)) / 0.9;
		return (0.5 + 0.45 * smooth(0.78, 0.95, q)) * (1 - smooth(0.95, 1, q));
	}, 96);

/** a soft orb of light */
const orbTip = () => drawField((x, y) => Math.exp(-(Math.hypot(...uv(x, y, 64)) ** 2) * 3.2) * (1 - smooth(0.9, 1, Math.hypot(...uv(x, y, 64)))), 64);

/** a firefly: a tiny hot point inside a wide, faint halo */
const fireflyTip = () =>
	drawField((x, y) => {
		const d2 = (Math.hypot(...uv(x, y, 64))) ** 2;
		return Math.max(Math.exp(-d2 * 90), 0.3 * Math.exp(-d2 * 5)) * (1 - smooth(0.85, 1, Math.sqrt(d2)));
	}, 64);

/** a burst of soft rays out of a centre */
const burstTip = () =>
	drawField((x, y) => {
		const [u, v] = uv(x, y, 128);
		const d = Math.hypot(u, v);
		const a = Math.atan2(v, u);
		const rays = Math.pow(0.5 + 0.5 * Math.cos(a * 12), 6) * 0.7 + Math.pow(0.5 + 0.5 * Math.cos(a * 12 + Math.PI), 10) * 0.4;
		return Math.max(rays * (1 - smooth(0.1, 0.92, d)), Math.exp(-d * d * 40)) * (1 - smooth(0.88, 0.95, d));
	}, 128);

/** a neon tube: a solid core inside a glow */
const neonTip = (core: number) => () =>
	drawField((x, y) => {
		const d = Math.hypot(...uv(x, y, 96));
		return d < core ? 1 : (0.45 * Math.exp(-(d - core) * 4.5) + 0.55 * (1 - smooth(core, core + 0.06, d))) * (1 - smooth(0.85, 1, d));
	}, 96);

/** smoke: ridged turbulence that curls (tiles) */
const smokeGrain = () =>
	drawField((x, y) => {
		const n = fbm(x, y, 256, 4, 5, 0.55, 31);
		return Math.pow(1 - Math.abs(2 * n - 1), 3) * 1.2;
	}, 256);

/** fire: turbulent tongues streaming upward (tiles) */
const fireGrain = () =>
	drawField((x, y) => {
		const n = fbm(x, y, 256, 4, 4, 0.5, 47);
		const s = 0.5 + 0.5 * Math.sin((2 * Math.PI * 6 * x) / 256 + n * 9);
		return smooth(0.2, 0.9, s * 0.7 + n * 0.5);
	}, 256);

/** steam: soft, upright, wavering veils (tiles) */
const steamGrain = () =>
	drawField((x, y) => {
		const n = fbm(x, y, 256, 3, 4, 0.5, 63);
		const s = 0.5 + 0.5 * Math.sin((2 * Math.PI * 5 * x) / 256 + Math.sin((2 * Math.PI * y) / 256) * 2 + n * 6);
		return clamp01(smooth(0.3, 0.75, n) * (0.3 + 0.7 * s));
	}, 256);

/** light shafts: soft parallel streaks of uneven width at a slant (tiles) */
const raysGrain = () => {
	const r = rng(71);
	const waves = [3, 5, 8, 13].map((k) => ({ k, p: r(), w: 0.6 + r() * 0.4 }));
	return drawField((x, y) => {
		let s = 0;
		for (const w of waves) s += w.w * Math.pow(Math.max(0, Math.sin(2 * Math.PI * ((w.k * (x - 2 * y)) / 256 + w.p))), 3);
		return clamp01(0.08 + s * 0.6);
	}, 256);
};

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Fire, Smoke & Light',
		description: 'Flames, embers and sparks, smoke and steam, soft glows, light rays, bokeh, fireflies and neon.',
		textures: [
			{ id: `${P}-flame`, name: 'Fire flame tongue', kind: 'tip', size: 128, draw: flameTip },
			{ id: `${P}-lick`, name: 'Fire flame lick', kind: 'tip', size: 128, draw: lickTip },
			{ id: `${P}-blaze`, name: 'Fire blaze', kind: 'tip', size: 128, draw: blazeTip },
			{ id: `${P}-candle`, name: 'Fire candle flame', kind: 'tip', size: 128, draw: candleTip },
			{ id: `${P}-ember`, name: 'Fire ember', kind: 'tip', size: 64, draw: emberTip },
			{ id: `${P}-spark`, name: 'Fire spark', kind: 'tip', size: 96, draw: sparkTip },
			{ id: `${P}-arc`, name: 'Fire electric arc', kind: 'tip', size: 128, draw: arcTip },
			{ id: `${P}-ash`, name: 'Fire ash flake', kind: 'tip', size: 64, draw: ashTip },
			{ id: `${P}-puff`, name: 'Fire smoke puff', kind: 'tip', size: 128, draw: puffTip },
			{ id: `${P}-curl`, name: 'Fire steam curl', kind: 'tip', size: 128, draw: curlTip },
			{ id: `${P}-disc`, name: 'Fire bokeh disc', kind: 'tip', size: 96, draw: discTip },
			{ id: `${P}-hex`, name: 'Fire bokeh hexagon', kind: 'tip', size: 96, draw: hexTip },
			{ id: `${P}-orb`, name: 'Fire light orb', kind: 'tip', size: 64, draw: orbTip },
			{ id: `${P}-firefly`, name: 'Firefly', kind: 'tip', size: 64, draw: fireflyTip },
			{ id: `${P}-burst`, name: 'Fire ray burst', kind: 'tip', size: 128, draw: burstTip },
			{ id: `${P}-neon`, name: 'Fire neon tube', kind: 'tip', size: 96, draw: neonTip(0.3) },
			{ id: `${P}-neon-fine`, name: 'Fire neon wire', kind: 'tip', size: 96, draw: neonTip(0.14) },
			{ id: `${P}-smoke`, name: 'Fire smoke turbulence', kind: 'grain', size: 256, draw: smokeGrain },
			{ id: `${P}-fire`, name: 'Fire turbulence', kind: 'grain', size: 256, draw: fireGrain },
			{ id: `${P}-steam`, name: 'Fire steam veils', kind: 'grain', size: 256, draw: steamGrain },
			{ id: `${P}-rays`, name: 'Fire light shafts', kind: 'grain', size: 256, draw: raysGrain }
		],
		brushes: [
			// ---- fire ----
			b({ slug: 'flame-tips', name: 'Flame tongues', description: 'Upright tongues of flame that shift in colour: paint a fire from the bottom up.', size: 14, spacing: 0.6, scatter: 0.5, sizeRandom: 0.5, hardness: 1, jitter: { hue: 0.35, light: 0.15 }, texture: { tip: `${P}-flame` } }),
			b({ slug: 'flame-licks', name: 'Flame licks', description: 'Flames that stream along the stroke: for trails of fire and burning edges.', size: 12, spacing: 0.7, followFull: true, angle: 0, sizeRandom: 0.3, sizePressure: 0.5, hardness: 1, jitter: { hue: 0.3 }, texture: { tip: `${P}-lick` } }),
			b({ slug: 'wildfire', name: 'Wildfire scatter', description: 'Big clusters of flames scattered wide, in reds, oranges and yellows.', size: 18, spacing: 0.4, scatter: 1.8, sizeRandom: 0.7, hardness: 1, opacity: 0.85, jitter: { hue: 0.5, light: 0.2 }, texture: { tip: `${P}-blaze` } }),
			b({ slug: 'gas-flames', name: 'Gas ring flames', description: 'A neat row of small, even flames, as on a gas burner or a row of candles.', size: 5, spacing: 1.3, sizeRandom: 0.15, hardness: 1, jitter: { hue: 0.1 }, texture: { tip: `${P}-flame` } }),
			b({ base: 'soft', slug: 'fire-shader', name: 'Fire turbulence shader', description: 'Soft shading full of streaming fire: fill a blaze, then add tongues on top.', size: 30, spacing: 3, opacity: 0.7, jitter: { hue: 0.3 }, texture: { grain: `${P}-fire`, grainScale: 0.8, grainStrength: 1 } }),
			stamp(P, 'candle', 'Candle flame stamp', `${P}-candle`, 14),
			b({ slug: 'fireball', name: 'Fireball puffs', description: 'Rolling, many-coloured puffs of fire for explosions and fireballs.', size: 16, spacing: 0.8, spin: true, scatter: 0.4, sizeRandom: 0.4, opacity: 0.6, hardness: 1, jitter: { hue: 0.5, sat: 0.2, light: 0.2 }, texture: { tip: `${P}-puff` } }),
			// ---- embers and sparks ----
			b({ slug: 'embers', name: 'Glowing embers', description: 'Hot embers drifting up from a fire, each a little different.', size: 3, spacing: 0.4, scatter: 5, sizeRandom: 0.7, hardness: 1, jitter: { hue: 0.3, light: 0.3 }, texture: { tip: `${P}-ember` } }),
			b({ slug: 'spark-streaks', name: 'Spark streaks', description: 'Sparks flying the way you draw, each with a bright head and a fading trail.', size: 10, spacing: 0.5, followFull: true, angle: 0, scatter: 1, sizeRandom: 0.6, hardness: 1, jitter: { hue: 0.2 }, texture: { tip: `${P}-spark` } }),
			b({ slug: 'spark-burst', name: 'Spark burst', description: 'Sparks shooting off every which way: grinders, fireworks and impacts.', size: 9, spacing: 0.4, spin: true, scatter: 2.5, sizeRandom: 0.6, hardness: 1, jitter: { hue: 0.25, light: 0.2 }, texture: { tip: `${P}-spark` } }),
			b({ slug: 'ash', name: 'Falling ash', description: 'Pale, ragged flakes of ash scattered and turning.', size: 4, spacing: 0.4, spin: true, scatter: 3, sizeRandom: 0.6, opacity: 0.75, hardness: 1, jitter: { light: 0.3 }, texture: { tip: `${P}-ash` } }),
			b({ slug: 'sparkler', name: 'Sparkler fizz', description: 'A dense fizz of tiny sparks in shifting colours, like a sparkler.', size: 4, spacing: 1.6, spin: true, scatter: 2.2, sizeRandom: 0.5, hardness: 1, jitter: { hue: 0.35, light: 0.3 }, texture: { tip: `${P}-spark` } }),
			b({ slug: 'arc', name: 'Electric arc', description: 'A crackling, jagged bolt of electricity along the stroke.', size: 14, spacing: 0.7, follow: true, angle: 0, sizeRandom: 0.2, hardness: 1, texture: { tip: `${P}-arc` } }),
			// ---- smoke and steam ----
			b({ slug: 'smoke-puffs', name: 'Smoke puffs', description: 'Soft, lumpy puffs that build into clouds of smoke.', size: 20, spacing: 0.8, spin: true, scatter: 0.6, sizeRandom: 0.4, opacity: 0.35, hardness: 1, texture: { tip: `${P}-puff` } }),
			b({ slug: 'smoke-wisps', name: 'Smoke wisps', description: 'Thin, wavering threads of smoke that follow the stroke.', size: 2.2, sizePressure: 0.4, opacity: 0.35, hardness: 0.4, smoothing: 1, texture: { strands: { count: 3, spread: 12, wobble: 1, taper: 1 } } }),
			b({ base: 'soft', slug: 'smoke-trail', name: 'Curling smoke trail', description: 'A soft trail of smoke full of curls and ridges.', size: 18, spacing: 3, opacity: 0.55, texture: { grain: `${P}-smoke`, grainScale: 0.7, grainStrength: 1 } }),
			b({ slug: 'billowing', name: 'Billowing smoke', description: 'Thick, dark, rolling smoke from a big fire.', size: 22, spacing: 1, spin: true, sizeRandom: 0.3, opacity: 0.6, hardness: 1, jitter: { light: 0.15 }, texture: { tip: 'pic-kr-tip-smoke' } }),
			b({ base: 'soft', slug: 'steam', name: 'Rising steam', description: 'Faint, wavering veils of steam over hot drinks, baths and vents.', size: 26, spacing: 3, opacity: 0.85, texture: { grain: `${P}-steam`, grainScale: 1.2, grainStrength: 1 } }),
			b({ slug: 'steam-curls', name: 'Steam curls', description: 'Little S-shaped curls of steam that stay upright as you dab them.', size: 12, spacing: 0.7, scatter: 0.4, sizeRandom: 0.3, opacity: 0.5, hardness: 1, texture: { tip: `${P}-curl` } }),
			b({ base: 'soft', slug: 'haze', name: 'Smoky haze', description: 'A big, faint, uneven haze to lay smoke or dust over a whole scene.', size: 30, spacing: 3, opacity: 0.75, texture: { grain: 'pic-acg-paper-3', grainScale: 2, grainStrength: 1 } }),
			// ---- glows ----
			b({ slug: 'soft-glow', name: 'Firelight flicker glow', description: 'A soft glow that swells and dims unevenly as you paint: the wavering light of fires and candles.', size: 30, spacing: 2.5, hardness: 0.12, opacity: 0.5, sizeRandom: 0.5, set: { opaque: [0.5, { random: [[0, -0.3], [1, 0.15]] }] } }),
			b({ slug: 'hot-core', name: 'Hot core glow', description: 'A glow with a strong centre that fades fast: the hot middle of a light.', size: 14, spacing: 3.5, hardness: 0.05, opacity: 0.6, opacityPressure: 0.5 }),
			b({ slug: 'rim-light', name: 'Rim light edge', description: 'A soft, thin line of light to run along the lit edge of a shape.', size: 3, spacing: 4, hardness: 0.3, opacity: 0.75, sizePressure: 0.8, smoothing: 2 }),
			// ---- rays ----
			b({ base: 'soft', slug: 'window-shafts', name: 'Window light shafts', description: 'Soft, slanting shafts of light through a window or trees.', size: 32, spacing: 3, opacity: 0.5, texture: { grain: `${P}-rays`, grainScale: 1, grainStrength: 1 } }),
			b({ slug: 'light-beam', name: 'Light beam sweep', description: 'A long, soft, flat beam of light along the stroke: spotlights and torches.', size: 16, spacing: 3, follow: true, ratio: 2.5, hardness: 0.1, opacity: 0.35 }),
			stamp(P, 'ray-burst', 'Ray burst stamp', `${P}-burst`, 26),
			// ---- bokeh and orbs ----
			b({ slug: 'bokeh', name: 'Bokeh discs', description: 'Out-of-focus discs of light in many sizes and tints, scattered.', size: 12, spacing: 0.6, scatter: 2.5, sizeRandom: 0.6, opacity: 0.4, hardness: 1, jitter: { hue: 0.4, light: 0.2 }, texture: { tip: `${P}-disc` } }),
			b({ slug: 'bokeh-hex', name: 'Hexagon bokeh', description: 'Six-sided out-of-focus lights, as a camera lens makes them.', size: 10, spacing: 0.35, scatter: 1.5, sizeRandom: 0.4, opacity: 0.45, hardness: 1, jitter: { light: 0.25 }, texture: { tip: `${P}-hex` } }),
			b({ slug: 'orbs', name: 'Floating light orbs', description: 'Soft round orbs of light: spirits, lanterns far away, magic.', size: 12, spacing: 0.3, scatter: 2, sizeRandom: 0.5, opacity: 0.55, hardness: 1, jitter: { hue: 0.2 }, texture: { tip: `${P}-orb` } }),
			b({ slug: 'fireflies', name: 'Fireflies', description: 'Tiny bright points in faint halos, scattered sparsely on a summer night.', size: 5, spacing: 0.2, scatter: 6, sizeRandom: 0.4, hardness: 1, jitter: { hue: 0.15 }, texture: { tip: `${P}-firefly` } }),
			b({ slug: 'dust-motes', name: 'Dust in the light', description: 'Fine, soft specks of dust floating in a beam of light.', size: 1.5, spacing: 0.5, scatter: 8, sizeRandom: 0.6, opacity: 0.5, hardness: 0.3 }),
			// ---- neon ----
			b({ slug: 'neon-tube', name: 'Neon tube', description: 'A glowing neon tube: a solid core in a soft halo, steadied for clean signs.', size: 8, spacing: 4, hardness: 1, smoothing: 2, texture: { tip: `${P}-neon` } }),
			b({ slug: 'neon-wire', name: 'Neon wire', description: 'A thin neon line with a wide glow, for fine lettering and outlines.', size: 6, spacing: 4, hardness: 1, smoothing: 2.5, texture: { tip: `${P}-neon-fine` } }),
			b({ slug: 'marquee', name: 'Marquee bulbs', description: 'A row of separate glowing bulbs along the stroke, as round a theatre sign.', size: 6, spacing: 0.55, hardness: 1, texture: { tip: `${P}-neon` } }),
			b({ slug: 'neon-flicker', name: 'Flickering neon', description: 'A neon line that flickers in strength and width along its length.', size: 7, spacing: 2.5, sizeRandom: 0.35, hardness: 1, jitter: { light: 0.45 }, set: { opaque: [0.85, { random: [[0, -0.5], [1, 0.15]] }] }, texture: { tip: `${P}-neon` } })
		]
	}
];
