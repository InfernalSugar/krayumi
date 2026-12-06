// Opens a .riv with Rive's own web runtime (no canvas needed to read it): prints the
// artboard, its first animation, and each named node's place after the animation's end.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
const here = path.dirname(fileURLToPath(import.meta.url));
const mod = await import(path.join(here, 'node_modules/@rive-app/canvas-advanced/canvas_advanced.mjs'));
const wasmBinary = fs.readFileSync(path.join(here, 'node_modules/@rive-app/canvas-advanced/rive.wasm'));
const rive = await mod.default({ wasmBinary });
const bytes = new Uint8Array(fs.readFileSync(process.argv[2]));
const file = await rive.load(bytes);
if (!file) { console.log('could not load'); process.exit(1); }
const ab = file.artboardByIndex(0);
const b = ab.bounds;
console.log(`artboard ${ab.name} ${Math.round(b.maxX - b.minX)}x${Math.round(b.maxY - b.minY)}`);
const anim = ab.animationByIndex(0);
console.log(`animation ${anim.name} ${anim.fps} fps ${anim.duration} frames`);
const inst = new rive.LinearAnimationInstance(anim, ab);
inst.advance((anim.duration - 1) / anim.fps);
inst.apply(1);
ab.advance(0);
const n = ab.node('Ink');
console.log(`node Ink at ${n.x.toFixed(1)},${n.y.toFixed(1)}`);
