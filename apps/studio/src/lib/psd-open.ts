/**
 * A Photoshop, Krita or Procreate file as a new project: its layers, groups and size (the app's Rust
 * side reads it: `readLayeredAnswer`).
 * The project starts unsaved, named after the file; saving makes a .ppstudio.
 */
import type { ReadPsd } from '@krayumi/paint/psd-read';
import { AREA_MAX, SIDE_MAX } from '@krayumi/paint/canvas-size';
import { readStyle } from '@krayumi/paint/layer-style';
import type { ProjectDoc } from './project';
import { asSpace } from '@krayumi/paint/colour-space';

/** A file's layers as the app's Rust side reads them: a layer may bring its effects as a
 * layer style. */
export type OpenedFile = Omit<ReadPsd, 'layers'> & {
	layers: (ReadPsd['layers'][number] & { style?: unknown })[];
	/** the colour space its profile says ("display-p3"; none or "srgb": sRGB) */
	space?: string;
};

/** Why a picture this size can't be a canvas ('' when it can). */
export function tooBig(width: number, height: number): string {
	if (width <= SIDE_MAX && height <= SIDE_MAX && width * height <= AREA_MAX) return '';
	return `it’s ${width} × ${height} px, and canvases go up to ${SIDE_MAX} px a side (8K)`;
}

export function psdToDoc(r: OpenedFile, fps: number): ProjectDoc {
	const layers = r.layers.map((l, i) => ({
		id: i + 1,
		name: l.name,
		opacity: l.opacity,
		blend: l.blend,
		visible: l.visible,
		locked: false,
		alphaLock: false,
		// (the bottom layer has nothing under it to clip to)
		clip: i > 0 && l.clip,
		imported: false,
		group: l.group,
		rgba: l.rgba,
		...(l.mask ? { mask: l.mask } : {}),
		...(readStyle(l.style) ? { style: readStyle(l.style) } : {})
	}));
	// nothing that could be kept (only adjustment layers, say): an empty layer to draw on
	if (!layers.length)
		layers.push({
			id: 1,
			name: 'Layer 1',
			opacity: 1,
			blend: 'normal',
			visible: true,
			locked: false,
			alphaLock: false,
			clip: false,
			imported: false,
			group: 0,
			rgba: new Uint8Array(r.width * r.height * 4)
		});
	return {
		width: r.width,
		height: r.height,
		...(asSpace(r.space) !== 'srgb' ? { space: asSpace(r.space) } : {}),
		fps,
		layers,
		groups: r.groups.map((g, i) => ({ id: i + 1, ...g })),
		activeLayer: layers[layers.length - 1].id,
		strokes: [],
		extra: {},
		scenes: []
	};
}

/** The project's name from the file's ("Hero.psd" → "Hero"). */
export const psdStem = (file: string) =>
	file.replace(/\.(psd|psb|kra|procreate)$/i, '') || 'Untitled';

/**
 * A Photoshop, Krita or Procreate file's layers, read by the app's Rust side (the
 * `read_psd`, `read_kra` and `read_procreate` commands' answer: a JSON header's length, the header, then each layer's
 * pixels, each followed by its mask when the header says it has one).
 */
export function readLayeredAnswer(buf: ArrayBuffer): OpenedFile {
	const bytes = new Uint8Array(buf);
	const n = new DataView(buf).getUint32(0, true);
	const head = JSON.parse(new TextDecoder().decode(bytes.subarray(4, 4 + n))) as Omit<
		ReadPsd,
		'layers'
	> & {
		layers: (Omit<ReadPsd['layers'][number], 'rgba' | 'mask'> & {
			mask?: boolean;
			style?: unknown;
		})[];
	};
	const area = head.width * head.height;
	let at = 4 + n;
	const take = (k: number) => {
		if (at + k > bytes.length) throw new Error('the file’s layers came back cut short');
		const part = bytes.slice(at, at + k);
		at += k;
		return part;
	};
	const layers = head.layers.map(({ mask, ...l }) => {
		const rgba = take(area * 4);
		return mask ? { ...l, rgba, mask: take(area) } : { ...l, rgba };
	});
	return { ...head, layers };
}

/** The app's command that reads a file (by its name): Krita, Procreate, else Photoshop. */
export const readCommand = (name: string) =>
	/\.kra$/i.test(name) ? 'read_kra' : /\.procreate$/i.test(name) ? 'read_procreate' : 'read_psd';
