import assert from 'node:assert/strict';
import { test } from 'node:test';
import { HEAD_START_DAYS, compare, due } from './early-to-everyone.mjs';

const NOW = Date.parse('2026-12-23T12:00:00Z');
const daysAgo = (d) => new Date(NOW - d * 86_400_000).toISOString();

test('versions are ordered as semver does', () => {
	const order = ['0.1.0', '0.1.1-beta.9', '0.1.1-beta.10', '0.1.1', '0.2.0-beta.1'];
	for (let i = 1; i < order.length; i++) {
		assert.equal(compare(order[i - 1], order[i]), -1, `${order[i - 1]} < ${order[i]}`);
		assert.equal(compare(order[i], order[i - 1]), 1);
	}
	assert.equal(compare('0.1.1-beta.9', '0.1.1-beta.9'), 0);
	assert.throws(() => compare('latest', '0.1.0'));
});

test('an early beta goes to everyone after its head start', () => {
	const beta = { version: '0.1.1-beta.9', pub_date: daysAgo(30) };
	const early = (d) => ({ version: '0.1.1-beta.10', pub_date: daysAgo(d) });
	assert.equal(HEAD_START_DAYS, 7);
	assert.equal(due(early(6.9), beta, NOW).yes, false);
	assert.equal(due(early(7), beta, NOW).yes, true);
	// (nobody has one yet: it still goes)
	assert.equal(due(early(8), null, NOW).yes, true);
});

test('nothing goes out twice, backwards or undated', () => {
	const beta = { version: '0.1.1-beta.10', pub_date: daysAgo(1) };
	assert.equal(due({ version: '0.1.1-beta.10', pub_date: daysAgo(9) }, beta, NOW).yes, false);
	assert.equal(due({ version: '0.1.1-beta.9', pub_date: daysAgo(9) }, beta, NOW).yes, false);
	assert.equal(due({ version: '0.1.1-beta.11' }, beta, NOW).yes, false);
	assert.equal(due(null, beta, NOW).yes, false);
});
