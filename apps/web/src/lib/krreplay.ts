/**
 * Interactive replays on the website: a `.krreplay` shared from the Krayumi app (Help ›
 * Replays… › Share this frame) read here, to be stepped through stroke by stroke.
 *
 * The file is a zip holding `replay.json` (the app's `engine/replay.rs`): the title, the
 * creator's name, the canvas size, the layers (bottom first) and every stroke in the
 * order drawn, as the app's stroke JSON (brush, colour, size, opacity, points with their
 * pressure and time). The zip is read with the browser's own `DecompressionStream`.
 */

export type ReplayPoint = { x: number; y: number; pressure: number; t: number };

export type ReplayStroke = {
	brushId: string;
	eraser: boolean;
	layer: number;
	color: string;
	size: number;
	opacity: number;
	points: ReplayPoint[];
};

export type Replay = {
	title: string;
	creator: string;
	width: number;
	height: number;
	/** bottom first: [id in the strokes, name] */
	layers: [number, string][];
	strokes: ReplayStroke[];
};

/** The most a replay may be, unpacked, and its strokes (as the app checks). */
const MAX_BYTES = 256 << 20;
const MAX_STROKES = 200_000;
const MAX_SIDE = 8192;

const u16 = (b: Uint8Array, at: number) => b[at] | (b[at + 1] << 8);
const u32 = (b: Uint8Array, at: number) =>
	(b[at] | (b[at + 1] << 8) | (b[at + 2] << 16) | (b[at + 3] << 24)) >>> 0;

/** A zip's entry `name`, unpacked (stored or deflated), or null if it has none. */
export async function zipEntry(zip: Uint8Array, name: string): Promise<Uint8Array | null> {
	// the end of the central directory: its last 22+ bytes
	let end = -1;
	for (let i = zip.length - 22; i >= Math.max(0, zip.length - 22 - 65535); i--) {
		if (u32(zip, i) === 0x06054b50) {
			end = i;
			break;
		}
	}
	if (end < 0) return null;
	const count = u16(zip, end + 10);
	let at = u32(zip, end + 16);
	const want = new TextEncoder().encode(name);
	for (let k = 0; k < count && at + 46 <= zip.length; k++) {
		if (u32(zip, at) !== 0x02014b50) return null;
		const method = u16(zip, at + 10);
		const size = u32(zip, at + 20);
		const full = u32(zip, at + 24);
		const n = u16(zip, at + 28);
		const extra = u16(zip, at + 30);
		const comment = u16(zip, at + 32);
		const local = u32(zip, at + 42);
		const here = zip.subarray(at + 46, at + 46 + n);
		if (here.length === want.length && here.every((v, i) => v === want[i])) {
			if (full > MAX_BYTES || u32(zip, local) !== 0x04034b50) return null;
			const start = local + 30 + u16(zip, local + 26) + u16(zip, local + 28);
			const data = zip.subarray(start, start + size);
			if (method === 0) return data.slice();
			if (method !== 8) return null;
			const out = new Blob([new Uint8Array(data)])
				.stream()
				.pipeThrough(new DecompressionStream('deflate-raw'));
			const bytes = new Uint8Array(await new Response(out).arrayBuffer());
			return bytes.length > MAX_BYTES ? null : bytes;
		}
		at += 46 + n + extra + comment;
	}
	return null;
}

const num = (v: unknown, or = 0) => (typeof v === 'number' && Number.isFinite(v) ? v : or);
const str = (v: unknown, max = 200) => (typeof v === 'string' ? v.slice(0, max) : '');

/** A `.krreplay`'s replay, checked; throws a reason a person can read. */
export async function readReplay(bytes: Uint8Array): Promise<Replay> {
	const json = await zipEntry(bytes, 'replay.json');
	if (!json) throw new Error('This isn’t a Krayumi replay (no replay.json inside).');
	let v: Record<string, unknown>;
	try {
		v = JSON.parse(new TextDecoder().decode(json));
	} catch {
		throw new Error('This replay is damaged (its replay.json doesn’t read).');
	}
	const width = num(v.width);
	const height = num(v.height);
	const strokes = Array.isArray(v.strokes) ? v.strokes : [];
	if (
		width < 1 ||
		height < 1 ||
		width > MAX_SIDE ||
		height > MAX_SIDE ||
		strokes.length > MAX_STROKES
	) {
		throw new Error('This replay’s canvas or strokes are out of range.');
	}
	const layers: [number, string][] = (Array.isArray(v.layers) ? v.layers : [])
		.filter((l): l is [unknown, unknown] => Array.isArray(l) && l.length === 2)
		.slice(0, 1000)
		.map(([id, name]) => [num(id), str(name, 100)]);
	return {
		title: str(v.title) || 'Untitled',
		creator: str(v.creator, 100) || 'Someone',
		width: Math.round(width),
		height: Math.round(height),
		layers,
		strokes: strokes
			.filter((s): s is Record<string, unknown> => !!s && typeof s === 'object')
			.map((s) => ({
				brushId: str(s.brushId, 120),
				eraser: s.eraser === true,
				layer: num(s.layer),
				color: /^#[0-9a-fA-F]{6}$/.test(str(s.color)) ? str(s.color) : '#16161a',
				size: num(s.size, 1),
				opacity: Math.min(1, Math.max(0, num(s.opacity, 1))),
				points: (Array.isArray(s.points) ? s.points : [])
					.filter((p): p is Record<string, unknown> => !!p && typeof p === 'object')
					.map((p) => ({
						x: num(p.x),
						y: num(p.y),
						pressure: Math.min(1, Math.max(0, num(p.pressure, 0.5))),
						t: num(p.t)
					}))
			}))
			.filter((s) => s.brushId && s.points.length > 0)
	};
}

/** A stroke's length (px), how long it took (s) and its speed (px a second). */
export function strokeSpeed(s: ReplayStroke): { length: number; secs: number; speed: number } {
	let length = 0;
	for (let i = 1; i < s.points.length; i++) {
		length += Math.hypot(s.points[i].x - s.points[i - 1].x, s.points[i].y - s.points[i - 1].y);
	}
	const secs =
		s.points.length > 1 ? Math.max(0, (s.points[s.points.length - 1].t - s.points[0].t) / 1000) : 0;
	return { length, secs, speed: secs > 0 ? length / secs : 0 };
}

/** A link's replay to fetch: only https (or this site's own path). */
export function replaySource(src: string | null, origin: string): URL | null {
	if (!src) return null;
	try {
		const u = new URL(src, origin);
		return u.protocol === 'https:' || u.origin === origin ? u : null;
	} catch {
		return null;
	}
}
