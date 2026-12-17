import assert from 'node:assert/strict';
import { test } from 'node:test';
import { clean, fileFor } from './supporters.mjs';

test('names are one plain line each, kept once, never a comment', () => {
	assert.equal(clean('  Ana \n María '), 'Ana María');
	assert.equal(clean('#1 fan'), null);
	assert.equal(clean('x'.repeat(41)), null);
	assert.equal(clean(7), null);
	const f = fileFor(['Sam', 'Ana', 'Sam', '', '#nope']);
	const lines = f.split('\n').filter((l) => l && !l.startsWith('#'));
	assert.deepEqual(lines, ['Sam', 'Ana']);
	assert.ok(f.startsWith('# Supporters'));
});
