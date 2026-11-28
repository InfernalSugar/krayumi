// The current app's own conversions, run on its own sources (packages/paint/src): an
// adjustment layer's saved spec into the numbers and tables the engine takes
// (`parseSpec`, `toneTables`, `mapTable`, as PaintCanvas.restoreLayers calls them), and a
// layer style from a file into the engine's numbers (`readStyle`, then `styleNumbers`, as
// project.ts's unpack and PaintCanvas's setRaw do).
//
//   node specs.mjs <in.json> <out.json>
//   in:  {"adjust": ["<spec json>", …], "style": [<style object or null>, …]}
//   out: {"adjust": [{"hue", "saturation", "brightness", "contrast", "tone": [..], "map": [..]}],
//         "style": [[numbers…], …]}
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..', '..', '..');
const src = (f) => pathToFileURL(join(root, 'packages', 'paint', 'src', f)).href;
const tone = await import(src('tone.ts'));
const style = await import(src('layer-style.ts'));

const [, , inPath, outPath] = process.argv;
const req = JSON.parse(readFileSync(inPath, 'utf8'));
const out = {
	adjust: (req.adjust ?? []).map((json) => {
		const s = tone.parseSpec(json);
		return {
			hue: s.hue,
			saturation: s.saturation,
			brightness: s.brightness,
			contrast: s.contrast,
			tone: [...tone.toneTables(s)],
			map: [...tone.mapTable(s.map)]
		};
	}),
	style: (req.style ?? []).map((v) => [...style.styleNumbers(style.readStyle(v))])
};
writeFileSync(outPath, JSON.stringify(out));
