import assert from 'node:assert/strict';
import test from 'node:test';
import {check, words} from './check-figures.mjs';

const result = {version:'1.0.0', without:{tokens:16_240_000, runs:3, passed:3, checks:3}, with:{tokens:8_120_000, runs:3, passed:3, checks:3}, also:['26%']};
const good = 'Without 16.2M tokens, with 8.12 million, 8,120,000 saved: 50% fewer in 6 runs. Small job: 26%.';
const faults = (text, other = {}, must = true) => check({...result, ...other}, [{name:'x', text, must}]);

test('the measured figures pass, however they are rounded', () => assert.deepEqual(faults(good), []));
test('another figure is refused', () => {
  for (const text of ['51%', '50.4%', '9M', '8.2 million', '1.2B', '8,120,001', '7 runs']) assert.equal(faults(text, {}, false).length, 1, text);
});
test('a text that must show them cannot leave them out', () => assert.equal(faults('Nothing here').length, 4));
test('a release note may say nothing', () => assert.deepEqual(faults('Fixes, 9,650 tokens at first', {}, false), []));
test('a result that does not add up is refused', () => {
  assert.equal(faults(good, {saved:8_000_000}).filter(f => f.startsWith('saved is')).length, 1);
  assert.equal(faults(good, {percent:60}).some(f => f.startsWith('percent is')), true);
  assert.equal(faults(good, {without:undefined}).length, 4);
  assert.equal(faults(good, {with:{...result.with, runs:2}}).includes('both sides need the same number of runs'), true);
  assert.equal(faults('', {with:{...result.with, tokens:20_000_000}}, false).length, 1);
});
test('a page is read without its styles, and a split figure is whole', () => {
  const page = words('<style>a{width:77%}</style><meta name="description" content="50% fewer"><img width="100%"><p><b>16.2</b><small>M</small></p><p>8.1M</p>');
  assert.deepEqual(faults(page), []);
  assert.equal(faults(words('<p>5<b>1</b><i>%</i></p>'), {}, false).length, 1);
});
