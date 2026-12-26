/* The parts of Home that need no browser: node --test ui/test/home.test.mjs */
import test from 'node:test';
import assert from 'node:assert/strict';
import vm from 'node:vm';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';

const read = f => readFileSync(join(import.meta.dirname, '..', f), 'utf8'), wide = c => c > '\u2fff' ? 66 : 36;
const pen = {measureText:s => ({width:[...s].reduce((n,c) => n+wide(c), 0)})}, w = {}, page = vm.createContext({window:w, console, document:{createElement:() => ({getContext:() => pen})}});
for (const f of ['format.js','icons/icons.js','test/data.js']) vm.runInContext(read(f), page);
vm.runInContext(read('home.js').replace('window.MemorieHome = {', 'window.inner = {grow, sign, plain, places}; window.MemorieHome = {'), page);
const {grow, sign, plain, places} = w.inner, ago = w.MemorieHome.ago, projects = w.MEMORIE;

test('times never reach the next unit', () => {
  for (const [m,t] of [[-3,'just now'],[0,'just now'],[1,'1 min ago'],[59.4,'59 min ago'],[59.7,'1 h ago'],[1409,'23 h ago'],[1435,'yesterday'],[2880,'2 days ago'],[43200,'a month ago'],[300*1440,'10 months ago'],[360*1440,'a year ago'],[1200000,'2 years ago']]) assert.equal(ago(m), t);
});
test('search ignores capitals and accents, however they are spelled', () => { assert.equal(plain('Cafe\u0301'), 'cafe'); assert.equal(plain('CAF\u00c9'), 'cafe'); });
test('a long name is cut to fit its sign', () => { assert.equal(sign('driftmap').text, 'driftmap'); const s = sign('x'.repeat(5000)); assert.ok(s.width <= 642 && s.text.endsWith('\u2026')); assert.equal(sign('').text, ''); });
test('projects of the same name say which folder they are in', () => {
  w.MEMORIE = [['a','Work/bank/api'],['b','Work/shop/api'],['c','x/one/lib/api'],['d','x/two/lib/api'],['e','x/web']].map(([id,root]) => ({id, root}));
  assert.deepEqual({...places([...'abcde'].map(id => ({id, name:id === 'e' ? 'web' : 'api'})))}, {a:'bank', b:'shop', c:'one/lib', d:'two/lib'});
});
test('nothing in a card leaves it, and next to nothing is covered', () => {
  let cards = 0, crowded = 0;
  for (const [cw,ch] of [[244,195],[276,221],[320,256],[357,286]]) for (const p of projects) for (const name of [p.name, 'api', 'a-very-long-project-name-that-never-seems-to-end']) {
    w.MEMORIE = [{...p, name}]; const s = grow({id:p.id, name}, cw, ch, 54), L = s.nodes.filter(n => n.kind < 3); let over = false;
    L.forEach((a,i) => { assert.ok(Math.abs(a.q[0])+a.w <= cw/2/s.unit, `${name} leaves the card`); for (const b of L.slice(0,i)) if ((a.w+b.w-Math.abs(a.q[0]-b.q[0]))*s.unit > 4 && ((a.s+b.s)/2-Math.abs(a.q[1]-b.q[1]))*s.unit > 4) over = true; });
    cards++; if (over) crowded++;
  }
  assert.ok(crowded <= cards*.03, `${crowded} of ${cards}`);
});
test('tokens are short, and a saving is told only when there is one', () => {
  const {tokens, percent} = w.MemorieHome;
  for (const [n,t] of [[0,'0'],[999,'999'],[1000,'1K'],[9960,'10K'],[48200,'48K'],[999499,'999K'],[999500,'1M'],[4900000,'4.9M'],[186e6,'186M'],[1.853e9,'1.9B']]) assert.equal(tokens(n), t);
  for (const [spent,saved,t] of [[186e6,7.9e6,'4%'],[62,38,'38%'],[1e6,10,'<1%'],[1,1e6,'99%'],[100,0,''],[100,-5,''],[null,48200,''],[null,null,'']]) assert.equal(percent(spent, saved), t);
});
test('the hint tells from what the saving comes, the largest first', () => {
  const {sources} = w.MemorieHome;
  assert.equal(sources([18e6, 26.7e6, 663e3, -4e6]), '27M from compacting earlier, 18M from lighter subagents, 663K from shorter command outputs, minus 4M for what Memorie added');
  assert.equal(sources([26e6, -2e6, 0, -4e6]), '26M from lighter subagents, minus 2M for compacting earlier and 4M for what Memorie added');
  assert.equal(sources([]), 'what Memorie avoided, minus what it added');
});
