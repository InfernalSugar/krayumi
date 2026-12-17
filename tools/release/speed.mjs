#!/usr/bin/env node
// Measured speed, published (S15-T17): each native release's performance check (the
// Native app run's perf.json, `krayumi --perf-check`) is compared with the last release's
// and added to speed.json, the history krayumi.com/speed shows.
//
//   node tools/release/speed.mjs <perf.json> <speed.json or - for none> <version> <sha> [--accept-slower]
//
// Writes the new history to stdout. Fails (exit 1) when the build is slower than the last
// release by more than SLOWER (frame time, median or slowest) or uses more memory by more
// than SLOWER, or misses a budget, unless --accept-slower (the release workflow's input,
// for a slowdown that's understood and wanted). The numbers come from GitHub's runners,
// which aren't all as fast: so frame times are compared for the machine's speed (`relative`:
// the frame time ÷ the time the same runner took over a fixed reference work, both the best
// of several rounds), and by milliseconds only with a release measured before that. SLOWER
// leaves room for what's left of the runners' noise.

import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

/** How much slower (or bigger) than the last release a build may be: 20 %. */
export const SLOWER = 1.2;
/** The most releases the history keeps. */
export const KEEP = 200;

/** One release's entry, from its perf.json. */
export function entry(perf, version, sha, date = new Date().toISOString()) {
	const n = (v) => (typeof v === 'number' && Number.isFinite(v) ? v : null);
	return {
		version,
		sha,
		date,
		width: perf.width,
		height: perf.height,
		layers: perf.layers,
		frames: perf.frames,
		medianMs: n(perf.medianMs),
		slowestMs: n(perf.slowestMs),
		wholeMs: n(perf.wholeMs),
		frameBudgetMs: n(perf.frameBudgetMs),
		memoryMb: n(perf.memoryMb),
		memoryBudgetMb: n(perf.memoryBudgetMb),
		threads: perf.threads,
		machineMs: n(perf.machineMs),
		relative: n(perf.relative),
		machine: 'GitHub Actions ubuntu-22.04 runner'
	};
}

/** What's wrong with a release's numbers, in words: budgets missed, and slower or bigger
 * than the last release by more than SLOWER. Empty: it may be released. */
export function problems(now, last) {
	const out = [];
	if (now.medianMs == null) out.push('the performance check has no frame time');
	if (now.medianMs != null && now.frameBudgetMs != null && now.medianMs > now.frameBudgetMs) {
		out.push(`a frame takes ${now.medianMs.toFixed(1)} ms, over the ${now.frameBudgetMs.toFixed(1)} ms budget`);
	}
	if (now.memoryMb != null && now.memoryBudgetMb != null && now.memoryMb > now.memoryBudgetMb) {
		out.push(`it takes ${now.memoryMb.toFixed(0)} MB, over the ${now.memoryBudgetMb.toFixed(0)} MB budget`);
	}
	if (last) {
		// (both measured against their runner's speed: the frames compared for it, so a
		// slower runner isn't a slower release)
		const fair = now.relative != null && last.relative != null && now.machineMs > 0 && last.machineMs > 0;
		const scale = fair ? now.machineMs / last.machineMs : 1;
		for (const [key, what, unit, scaled] of [
			['medianMs', 'a frame (median)', 'ms', true],
			['slowestMs', 'the slowest frame', 'ms', true],
			['memoryMb', 'memory', 'MB', false]
		]) {
			const a = last[key] == null ? null : last[key] * (scaled ? scale : 1);
			const b = now[key];
			if (a != null && b != null && a > 0 && b > a * SLOWER) {
				const how = scaled && fair ? ' (for this runner\'s speed)' : '';
				out.push(
					`${what}: ${b.toFixed(1)} ${unit}, ${Math.round((b / a - 1) * 100)} % more than ${last.version}'s ${a.toFixed(1)} ${unit}${how}`
				);
			}
		}
	}
	return out;
}

/** The history with this release added (a release published again replaces its entry). */
export function added(history, e) {
	const list = (Array.isArray(history?.releases) ? history.releases : []).filter((r) => r.version !== e.version);
	list.push(e);
	return {
		about:
			"Krayumi's measured speed, one entry a release: the performance check (krayumi --perf-check) run on the release's build. See https://krayumi.com/speed for the method.",
		releases: list.slice(-KEEP)
	};
}

function main(argv) {
	const accept = argv.includes('--accept-slower');
	const [perfPath, historyPath, version, sha] = argv.filter((a) => !a.startsWith('--'));
	if (!perfPath || !historyPath || !version || !sha) {
		console.error('usage: speed.mjs <perf.json> <speed.json|-> <version> <sha> [--accept-slower]');
		return 2;
	}
	const perf = JSON.parse(readFileSync(perfPath, 'utf8'));
	let history = null;
	if (historyPath !== '-') {
		try {
			history = JSON.parse(readFileSync(historyPath, 'utf8'));
		} catch {
			history = null;
		}
	}
	const e = entry(perf, version, sha);
	const earlier = (history?.releases ?? []).filter((r) => r.version !== version);
	const last = earlier[earlier.length - 1];
	const wrong = problems(e, last);
	for (const w of wrong) console.error(`${accept ? 'accepted' : 'slower'}: ${w}`);
	if (wrong.length && !accept) {
		console.error('Not released: this build is slower than the last release. Fix it, or run the release with "accept slower" if the slowdown is wanted.');
		return 1;
	}
	process.stdout.write(JSON.stringify(added(history, e), null, 2) + '\n');
	return 0;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
	process.exit(main(process.argv.slice(2)));
}
