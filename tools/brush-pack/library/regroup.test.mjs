// The families of the private brush library made into packs (engine.mjs, regroup).
//   node --test tools/brush-pack/library/regroup.test.mjs
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { regroup } from './engine.mjs';

const slugs = (n, k = 'b') => Array.from({ length: n }, (_, i) => `${k}${i}`);
const family = (id, list) => ({
	id,
	textures: [{ id: `${id}-tip`, name: `${id} tip`, kind: 'tip' }],
	brushes: list.map((s) => ({ id: `${id}-${s}`, name: `${id} ${s}`, texture: { tip: `${id}-tip`, grain: 'paper' } }))
});
const set = (id, take) => ({ id, name: id.toUpperCase(), description: '', take });
const families = () => [family('oak', [...slugs(30), 'same']), family('elm', [...slugs(10, 'c'), 'same'])];
const good = [
	set('one', { oak: slugs(20).join(' ') }),
	set('two', { oak: [...slugs(30).slice(20), 'same'].join(' '), elm: [...slugs(10, 'c'), 'same'].join('\n ') })
];

test('every brush and its pictures take their pack\'s name; a picture two packs use is in both', () => {
	const [one, two] = regroup(families(), good);
	assert.equal(one.brushes.length, 20);
	assert.equal(two.brushes.length, 22);
	assert.deepEqual(one.brushes[0], { id: 'one-b0', name: 'oak b0', texture: { tip: 'one-tip', grain: 'paper' } });
	assert.deepEqual(one.textures.map((t) => [t.id, t.name]), [['one-tip', 'oak tip']]);
	// (a slug both families have, and a picture: the second says whose it is)
	assert.ok(two.brushes.some((b) => b.id === 'two-same') && two.brushes.some((b) => b.id === 'two-elm-same'));
	assert.deepEqual(two.textures.map((t) => [t.id, t.name]), [['two-tip', 'oak tip (TWO)'], ['two-elm-tip', 'elm tip']]);
});

test('a brush left out, taken twice or unknown is refused, and a pack too small or big', () => {
	assert.throws(() => regroup(families(), [good[0]]), /in no pack.*oak-b20/);
	assert.throws(() => regroup(families(), [good[0], good[0]]), /oak-b0 is in one and one/);
	assert.throws(() => regroup(families(), [set('x', { oak: 'nope' })]), /no brush oak-nope/);
	assert.throws(() => regroup(families(), [set('x', { oak: 'b0 b1' })]), /2 brushes/);
	assert.throws(() => regroup(families(), [set('x', { oak: slugs(26).join(' ') })]), /26 brushes/);
});
