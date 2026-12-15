// The grader's and the drills' WebAssembly, ready for every test (in node there's no fetch
// for its URL: read from its file).
import { loadWasm } from '#lib/server/wasm.js';

loadWasm();
