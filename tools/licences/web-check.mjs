#!/usr/bin/env node
// The website's production packages may only use these licences (the same list the native
// app's crates use: tools/licences/about.toml). Reads `pnpm licenses list --prod --json`
// on stdin and fails naming any package under another licence.
//
//   pnpm licenses list --prod --json | node tools/licences/web-check.mjs
import { readFileSync } from 'node:fs';

const ACCEPTED = new Set([
	'MIT', 'Apache-2.0', 'BSD-2-Clause', 'BSD-3-Clause', 'ISC', 'Zlib', 'Unicode-3.0',
	'MPL-2.0', 'CC0-1.0', 'BSL-1.0', '0BSD', 'OFL-1.1', 'Unlicense', 'MIT-0',
	'CC-BY-4.0', 'Python-2.0', 'BlueOak-1.0.0'
]);

/** Whether an SPDX expression is allowed: one side of an OR, every side of an AND. */
export function allowed(expr) {
	const e = expr.replace(/[()]/g, ' ').trim();
	if (/\sOR\s/.test(e)) return e.split(/\s+OR\s+/).some(allowed);
	if (/\sAND\s/.test(e)) return e.split(/\s+AND\s+/).every(allowed);
	return ACCEPTED.has(e.trim());
}

const input = readFileSync(0, 'utf8');
const byLicence = JSON.parse(input);
const bad = [];
let n = 0;
for (const [licence, pkgs] of Object.entries(byLicence)) {
	n += pkgs.length;
	if (!allowed(licence)) for (const p of pkgs) bad.push(`${p.name} ${p.versions?.join(', ') ?? ''}: ${licence}`);
}
if (bad.length) {
	console.error(`Packages under a licence not on the list (tools/licences/web-check.mjs):\n${bad.join('\n')}`);
	process.exit(1);
}
console.log(`${n} production packages, every licence on the list.`);
