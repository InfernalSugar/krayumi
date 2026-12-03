// A project's colour space (S13-T03): sRGB, or Display P3 (the wider gamut of modern
// phones, tablets and Macs). The pixels are numbers in that space; both spaces share
// sRGB's tone curve, so painting works the same and only what the numbers mean differs.
// The same maths as crates/colour (Rust), so the two agree.

export type ColourSpace = 'srgb' | 'display-p3';

export const SPACES: { id: ColourSpace; name: string; note: string }[] = [
	{ id: 'srgb', name: 'sRGB', note: 'Every screen and file. The usual choice.' },
	{
		id: 'display-p3',
		name: 'Display P3',
		note: 'Wider colours, as Apple screens and newer phones and tablets show them. Other screens show them as close as they can.'
	}
];

export const spaceName = (s: ColourSpace) => (s === 'display-p3' ? 'Display P3' : 'sRGB');

/** A space from a file or setting: anything not known is sRGB. */
export const asSpace = (v: unknown): ColourSpace => (v === 'display-p3' ? 'display-p3' : 'srgb');

type Mat3 = [number[], number[], number[]];

// linear RGB → linear RGB, from each space's primaries and D65 white (as CSS Color 4)
const P3_TO_SRGB: Mat3 = [
	[1.22494017628056, -0.22494017628056, 0],
	[-0.04205695470968816, 1.04205695470969, 0],
	[-0.0196375545903344, -0.07863604555063189, 1.09827360014097]
];
const SRGB_TO_P3: Mat3 = [
	[0.8224619687143623, 0.177538031285638, 0],
	[0.0331941983634523, 0.9668058016365477, 0],
	[0.0170826308417931, 0.07239744066396346, 0.9105199285442445]
];

/** sRGB's tone curve: encoded 0–1 → light. */
export const decode = (v: number) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
/** Light 0–1 → encoded. */
export const encode = (v: number) => (v <= 0.0031308 ? v * 12.92 : 1.055 * v ** (1 / 2.4) - 0.055);

const STEPS = 16384;
let LIGHT: Float32Array | null = null;
let BYTE: Uint8Array | null = null;
function tables(): [Float32Array, Uint8Array] {
	if (!LIGHT || !BYTE) {
		LIGHT = new Float32Array(256);
		for (let i = 0; i < 256; i++) LIGHT[i] = decode(i / 255);
		BYTE = new Uint8Array(STEPS);
		for (let i = 0; i < STEPS; i++) BYTE[i] = Math.round(encode(i / (STEPS - 1)) * 255);
	}
	return [LIGHT, BYTE];
}

function matrix(from: ColourSpace, to: ColourSpace): Mat3 | null {
	if (from === to) return null;
	return from === 'display-p3' ? P3_TO_SRGB : SRGB_TO_P3;
}

/**
 * Straight-alpha RGBA8 pixels from `from` into `to`, in place (alpha kept; colours outside
 * `to`'s gamut clipped). Only the pixels in [start, end) (in pixels) when given.
 */
export function convertRgba(
	px: Uint8Array | Uint8ClampedArray,
	from: ColourSpace,
	to: ColourSpace,
	start = 0,
	end = px.length >> 2
) {
	const m = matrix(from, to);
	if (!m) return;
	const [light, byte] = tables();
	const [[a, b, c], [d, e, f], [g, h, k]] = m;
	const K = STEPS - 1;
	const q = (v: number) => byte[((v <= 0 ? 0 : v >= 1 ? 1 : v) * K + 0.5) | 0];
	for (let i = start * 4, n = end * 4; i < n; i += 4) {
		const r = light[px[i]];
		const gg = light[px[i + 1]];
		const bb = light[px[i + 2]];
		px[i] = q(a * r + b * gg + c * bb);
		px[i + 1] = q(d * r + e * gg + f * bb);
		px[i + 2] = q(g * r + h * gg + k * bb);
	}
}

/** One colour (`#rrggbb`) from `from` into `to`. */
export function convertHex(hex: string, from: ColourSpace, to: ColourSpace): string {
	const m = /^#([0-9a-f]{6})$/i.exec(hex);
	if (!m || from === to) return hex;
	const n = parseInt(m[1], 16);
	const px = Uint8Array.of(n >> 16, (n >> 8) & 255, n & 255, 255);
	convertRgba(px, from, to);
	return '#' + [px[0], px[1], px[2]].map((v) => v.toString(16).padStart(2, '0')).join('');
}

/** The CSS for a colour's numbers (`#rrggbb`) in `space`, as a wide-gamut screen shows it. */
export function cssColour(hex: string, space: ColourSpace): string {
	const m = /^#([0-9a-f]{6})$/i.exec(hex);
	if (!m || space === 'srgb') return hex;
	const n = parseInt(m[1], 16);
	const v = [n >> 16, (n >> 8) & 255, n & 255].map((x) => +(x / 255).toFixed(4));
	return `color(display-p3 ${v.join(' ')})`;
}

let p3Canvas: boolean | null = null;
/**
 * Whether this browser's canvases hold Display P3 pixels (and so show them wider on a
 * wide-gamut screen): Safari / WKWebView and Chromium do; WebKitGTK (Linux) doesn't yet.
 */
export function canvasKnowsP3(): boolean {
	if (p3Canvas === null) {
		try {
			const c = document.createElement('canvas');
			c.width = c.height = 1;
			const g = c.getContext('2d', { colorSpace: 'display-p3' });
			p3Canvas = g?.getContextAttributes?.().colorSpace === 'display-p3';
		} catch {
			p3Canvas = false;
		}
	}
	return p3Canvas;
}

/**
 * Read pixels from a 2D context as numbers in `space`: the browser's own conversion where
 * the context is in that space already (it colour-manages a picture drawn into it, from its
 * profile), ours from sRGB otherwise.
 */
export function pixelsIn(
	g: CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D,
	space: ColourSpace,
	x: number,
	y: number,
	w: number,
	h: number
): Uint8ClampedArray {
	const d = g.getImageData(x, y, w, h);
	const got = asSpace((d as ImageData & { colorSpace?: string }).colorSpace);
	if (got !== space) convertRgba(d.data, got, space);
	return d.data;
}

/** A 2D context for pictures in `space` (where the browser knows it). */
export function context2d(
	c: HTMLCanvasElement,
	space: ColourSpace,
	opts: CanvasRenderingContext2DSettings = {}
): CanvasRenderingContext2D | null {
	return c.getContext('2d', space === 'srgb' ? opts : { ...opts, colorSpace: space });
}

/** [`context2d`] for an OffscreenCanvas. */
export function offscreen2d(
	c: OffscreenCanvas,
	space: ColourSpace,
	opts: CanvasRenderingContext2DSettings = {}
): OffscreenCanvasRenderingContext2D | null {
	return c.getContext('2d', space === 'srgb' ? opts : { ...opts, colorSpace: space });
}

/**
 * `v` (settings as JSON values: a layer style, a text layer's description, palettes) with
 * every colour written `#rrggbb` (or `#rrggbbaa`) through `f`, everything else as it was.
 */
export function recolourJson<T>(v: T, f: (hex: string) => string): T {
	if (typeof v === 'string') {
		const m = /^#([0-9a-f]{6})([0-9a-f]{2})?$/i.exec(v);
		return (m ? f(`#${m[1].toLowerCase()}`) + (m[2] ?? '') : v) as T;
	}
	if (Array.isArray(v)) return v.map((x) => recolourJson(x, f)) as T;
	if (v && typeof v === 'object')
		return Object.fromEntries(
			Object.entries(v as Record<string, unknown>).map(([k, x]) => [k, recolourJson(x, f)])
		) as T;
	return v;
}

/** The print preview: a look-up table from the app (`print_proof`) and how to use it. */
export interface Proof {
	/** n×n×n entries over the project's RGB (red fastest), four bytes each: the colour as
	 * printed (RGB) and 255 where the press can't print it */
	lut: Uint8Array;
	n: number;
	/** mark what the press can't print (in grey) */
	warn: boolean;
	/** show the colours as printed (false: only the warning, the rest as they are) */
	show?: boolean;
}

/** What gamut-warned pixels are painted (a flat mid grey, as Photoshop does). */
export const GAMUT_GREY = 128;

/**
 * Pixels (straight RGBA8, in place) as the press would print them: each colour looked up in
 * the proof's table (trilinear). With `warn`, colours it can't print are painted grey.
 */
export function applyProof(px: Uint8Array | Uint8ClampedArray, p: Proof) {
	const { lut, n, warn } = p;
	const show = p.show ?? true;
	const k = (n - 1) / 255;
	const s1 = 4;
	const s2 = n * 4;
	const s3 = n * n * 4;
	for (let i = 0; i < px.length; i += 4) {
		const fr = px[i] * k;
		const fg = px[i + 1] * k;
		const fb = px[i + 2] * k;
		const r0 = Math.min(n - 2, fr | 0);
		const g0 = Math.min(n - 2, fg | 0);
		const b0 = Math.min(n - 2, fb | 0);
		const dr = fr - r0;
		const dg = fg - g0;
		const db = fb - b0;
		const base = b0 * s3 + g0 * s2 + r0 * s1;
		if (warn) {
			// (the nearest grid point says)
			const near = base + (dr > 0.5 ? s1 : 0) + (dg > 0.5 ? s2 : 0) + (db > 0.5 ? s3 : 0);
			if (lut[near + 3]) {
				px[i] = px[i + 1] = px[i + 2] = GAMUT_GREY;
				continue;
			}
		}
		if (!show) continue;
		for (let c = 0; c < 3; c++) {
			const o = base + c;
			const c00 = lut[o] + (lut[o + s1] - lut[o]) * dr;
			const c10 = lut[o + s2] + (lut[o + s2 + s1] - lut[o + s2]) * dr;
			const c01 = lut[o + s3] + (lut[o + s3 + s1] - lut[o + s3]) * dr;
			const c11 = lut[o + s3 + s2] + (lut[o + s3 + s2 + s1] - lut[o + s3 + s2]) * dr;
			const c0 = c00 + (c10 - c00) * dg;
			const c1 = c01 + (c11 - c01) * dg;
			px[i + c] = c0 + (c1 - c0) * db + 0.5;
		}
	}
}
