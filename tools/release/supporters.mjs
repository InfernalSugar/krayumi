#!/usr/bin/env node
// The supporters' names for the app's credits (S17-T12): subscribers who chose to be listed,
// from krayumi.com/api/supporters, written to apps/native/assets/credits/supporters.txt (one a
// line, sorted as the site sorts them). Run before a release (the Supporters workflow does it
// every week and opens a pull request when the list changed).
//
//   node tools/release/supporters.mjs [--site https://krayumi.com] [--out <file>]
//
// The site down or not offering it yet: the file is left as it is (exit 0, said why).
import { readFile, writeFile } from 'node:fs/promises';
import { parseArgs } from 'node:util';

const { values } = parseArgs({
	options: {
		site: { type: 'string', default: process.env.SUPPORTERS_SITE ?? 'https://krayumi.com' },
		out: { type: 'string', default: 'apps/native/assets/credits/supporters.txt' }
	}
});

const HEAD = `# Supporters: subscribers who chose to be listed in Help › About Krayumi (S17-T12), one name a
# line. Made from krayumi.com/api/supporters by tools/release/supporters.mjs before a release;
# lines starting with # are left out.
`;

/** A name as the app shows it: one line, no #-start (a comment), at most 40 characters. */
export function clean(name) {
	if (typeof name !== 'string') return null;
	const n = name.replace(/[\p{Cc}\p{Cf}]/gu, '').replace(/\s+/g, ' ').trim();
	if (!n || n.startsWith('#') || [...n].length > 40) return null;
	return n;
}

/** The file for these names. */
export function fileFor(names) {
	const list = [...new Set(names.map(clean).filter(Boolean))];
	return HEAD + list.map((n) => `${n}\n`).join('');
}

async function main() {
	const url = `${values.site.replace(/\/+$/, '')}/api/supporters`;
	let names;
	try {
		const res = await fetch(url, { signal: AbortSignal.timeout(20_000) });
		if (!res.ok) {
			console.log(`${url} answered ${res.status}: the list is left as it is.`);
			return;
		}
		const body = await res.json();
		if (!Array.isArray(body?.names)) {
			console.log(`${url} gave no names: the list is left as it is.`);
			return;
		}
		names = body.names;
	} catch (e) {
		console.log(`Couldn't reach ${url} (${e.message}): the list is left as it is.`);
		return;
	}
	const next = fileFor(names);
	const now = await readFile(values.out, 'utf8').catch(() => '');
	if (now === next) {
		console.log('The supporters list is up to date.');
		return;
	}
	await writeFile(values.out, next);
	console.log(`Wrote ${names.length} supporter${names.length === 1 ? '' : 's'} to ${values.out}.`);
}

if (import.meta.url === `file://${process.argv[1]}`) await main();
