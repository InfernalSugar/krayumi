/**
 * The grader's WebAssembly (with the drills: `crates/grader-wasm`), loaded on the server from
 * its file: on the server there's no `fetch` for the `.wasm` URL the browser build uses.
 * Called at start-up (`hooks.server.ts`) and by the tests' setup, so pages can draw drill
 * targets while rendering.
 */
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { initSync } from 'krayumi-grader-wasm';

let loaded = false;

export function loadWasm() {
	if (loaded) return;
	const require = createRequire(import.meta.url);
	initSync({ module: readFileSync(require.resolve('krayumi-grader-wasm/grader_bg.wasm')) });
	loaded = true;
}
