// node --test tools/release/speed.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { entry, problems, added, SLOWER, KEEP } from './speed.mjs';

const perf = (medianMs, slowestMs = medianMs * 2, memoryMb = 700, machineMs) => ({
	width: 1920,
	height: 1080,
	layers: 32,
	frames: 48,
	medianMs,
	slowestMs,
	wholeMs: medianMs * 3,
	frameBudgetMs: 1000 / 24,
	memoryMb,
	memoryBudgetMb: 1536,
	threads: 4,
	...(machineMs ? { machineMs, relative: medianMs / machineMs } : {})
});

test('a release as fast as the last one goes out', () => {
	const last = entry(perf(10), '0.1.0', 'a');
	assert.deepEqual(problems(entry(perf(11), '0.1.1', 'b'), last), []);
	assert.deepEqual(problems(entry(perf(10), '0.1.0', 'a'), undefined), []);
});

test('slower than the last release by more than SLOWER is stopped', () => {
	const last = entry(perf(10), '0.1.0', 'a');
	const now = entry(perf(10 * SLOWER + 1), '0.1.1', 'b');
	const p = problems(now, last);
	assert.equal(p.length, 2, p.join('\n'));
	assert.match(p[0], /a frame \(median\).*0\.1\.0/);
	// memory too
	assert.equal(problems(entry(perf(10, 20, 900), '0.1.1', 'b'), last).length, 1);
});

test('a missed budget is stopped even with nothing to compare', () => {
	assert.match(problems(entry(perf(50), '0.1.0', 'a'))[0], /budget/);
	assert.match(problems(entry(perf(10, 20, 2000), '0.1.0', 'a'))[0], /MB budget/);
	assert.match(problems(entry({}, '0.1.0', 'a'))[0], /no frame time/);
});

test('the history adds a release, replaces one published again, and keeps the newest', () => {
	let h = added(null, entry(perf(10), '0.1.0', 'a'));
	h = added(h, entry(perf(11), '0.1.1', 'b'));
	h = added(h, entry(perf(9), '0.1.1', 'c'));
	assert.deepEqual(
		h.releases.map((r) => [r.version, r.sha]),
		[
			['0.1.0', 'a'],
			['0.1.1', 'c']
		]
	);
	for (let i = 0; i < KEEP + 5; i++) h = added(h, entry(perf(10), `1.${i}.0`, 'x'));
	assert.equal(h.releases.length, KEEP);
	assert.equal(h.releases.at(-1).version, `1.${KEEP + 4}.0`);
});

test('a slower runner is not a slower release: frames are compared for its speed', () => {
	const last = entry(perf(10, 20, 700, 5), '0.1.0', 'a');
	// a runner half as fast: everything takes twice as long, nothing to stop
	assert.deepEqual(problems(entry(perf(20, 40, 700, 10), '0.1.1', 'b'), last), []);
	// a faster runner that hides a slowdown is still caught
	const p = problems(entry(perf(13, 16, 700, 5 * 0.8), '0.1.1', 'b'), last);
	assert.equal(p.length, 1, p.join('\n'));
	assert.match(p[0], /a frame \(median\).*for this runner's speed/);
	// a release measured before the runner's speed was: milliseconds, as before
	const old = entry(perf(10), '0.0.9', 'z');
	assert.equal(problems(entry(perf(20, 40, 700, 10), '0.1.1', 'b'), old).length, 2);
});
