/* Refuses a page that shows other figures than the measured ones.
   node scripts/check-figures.mjs bench/results/0.1.4.json README.md site/index.html site/scene.js [--notes notes.md]
   The result file is the one site/tools/figures.mjs reads: `version`, and `without` and `with`, each {tokens, runs, passed, checks},
   sums over every run. `also` can list other measured figures that a text shows, as they are written: ["26%"].
   README and the page must show the percentage and the three amounts. In every file, each percentage, each amount in
   millions or more and each number of runs must be one of those measured. */
import {readFileSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {short} from '../site/tools/figures.mjs';

export function check(result, texts) {
  const faults = [], a = result.without, b = result.with;
  if (!result.version) faults.push('the result has no version');
  for (const side of ['without', 'with']) for (const key of ['tokens', 'runs', 'passed', 'checks']) if (!Number.isSafeInteger(result[side]?.[key]) || result[side][key] < (key === 'passed' ? 0 : 1)) faults.push(`the result's ${side}.${key} is not a whole number`);
  if (faults.length) return faults;
  const without = a.tokens, spent = b.tokens, saved = without - spent, percent = saved / without * 100, runs = {without:a.runs, with:b.runs};
  if (a.runs !== b.runs) faults.push('both sides need the same number of runs');
  if (result.saved != null && result.saved !== saved) faults.push(`saved is ${result.saved}, and without less with is ${saved}`);
  if (result.percent != null && Math.abs(result.percent - percent) > .5) faults.push(`percent is ${result.percent}, and saved is ${percent.toFixed(2)}% of without`);
  if (saved <= 0) faults.push('nothing was saved, so no text may say so');

  const rounded = (value, places) => places.map(n => String(+value.toFixed(n))), also = (result.also || []).map(text => plain(text));
  const shares = new Set(rounded(percent, [0, 1, 2]));
  const amounts = {without, with:spent, saved}, written = value => [...rounded(value / 1e6, [0, 1, 2, 3]).map(n => n+'M'), ...rounded(value / 1e9, [1, 2, 3]).map(n => n+'B')];
  const known = new Set(Object.values(amounts).flatMap(written)), counts = new Set([runs.without, runs.with, runs.without + runs.with].map(String));
  for (const {name, text, must} of texts) {
    const seen = {shares:new Set(), amounts:new Set()}, lines = plain(text).split('\n');
    lines.forEach((line, i) => {
      const wrong = shown => { if (!also.some(other => other === shown)) faults.push(`${name}:${i+1}: ${shown} was not measured: ${line.trim().slice(0, 110)}`); };
      for (const [shown, n] of line.matchAll(/(?<![\d.,])(\d+(?:\.\d+)?)%/g)) shares.has(String(+n)) ? seen.shares.add(n) : wrong(shown);
      for (const [shown, n, unit] of line.matchAll(/(?<![\d.,])(\d+(?:\.\d+)?)([MB])(?![\w])/g)) { const form = +n+unit; known.has(form) ? seen.amounts.add(form) : wrong(shown); }
      for (const [shown] of line.matchAll(/(?<![\d.,])\d{1,3}(?:,\d{3}){2,}(?![\d,])/g)) { const n = +shown.replaceAll(',', ''); Object.values(amounts).includes(n) ? seen.amounts.add(n) : wrong(shown); }
      for (const [shown, n] of line.matchAll(/(?<![\d.,])(\d+) (?:measured |real |test |benchmark |paired )*runs\b/g)) if (!counts.has(n)) wrong(shown);
    });
    if (!must) continue;
    if (!seen.shares.size) faults.push(`${name}: does not show the ${Math.round(percent)}% measured`);
    for (const [what, value] of Object.entries(amounts)) if (![...written(value), value].some(form => seen.amounts.has(form)) && !plain(text).includes(short(value))) faults.push(`${name}: does not show the tokens ${what === 'saved' ? 'saved' : what+' Memorie'}: ${short(value)}`);
  }
  return faults;
}

/* One way of writing each figure: 8.1M, 48%. */
const plain = text => text.replace(/&nbsp;|&#160;|\u00a0|\u202f|\u2009/g, ' ').replace(/(\d) ?(?:percent|per cent|%)/gi, '$1%').replace(/(\d) ?(?:million|M)\b/g, '$1M').replace(/(\d) ?(?:billion|B)\b/g, '$1B');

/* The words of a page and of its descriptions, not its styles or code; a figure may be split by small tags. */
export const words = html => html.replace(/<!--[^]*?-->/g, '').replace(/<(style|script)\b[^]*?<\/\1>/g, text => text.replace(/[^\n]/g, ''))
  .replace(/<[^>]*>/g, tag => [...tag.matchAll(/\b(?:content|alt|aria-label|title)="([^"]*)"/g)].map(m => ` ${m[1].replace(/^width=.*/, '')} `).join('') + (/^<\/?(?:a|abbr|b|data|em|i|small|span|strong|sub|sup)\b/.test(tag) ? '' : ' ') + tag.replace(/[^\n]/g, ''));

/* In code, the only figures that are words for people are the amounts. */
const code = text => text.replace(/%/g, ' ').replace(/(\d)\s*B\b/g, '$1');

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2), at = args.indexOf('--notes'), notes = at < 0 ? [] : args.splice(at, 2).slice(1), [file, ...names] = args;
  if (!file || !names.length) { console.error('Usage: check-figures.mjs result.json file… [--notes file]'); process.exit(2); }
  const read = name => { const text = readFileSync(name, 'utf8'); return /\.html$/.test(name) ? words(text) : /\.m?js$/.test(name) ? code(text) : words(text); };
  const texts = [...names.map(name => ({name, text:read(name), must:!/\.m?js$/.test(name)})), ...notes.map(name => ({name, text:read(name), must:false}))];
  const faults = check(JSON.parse(readFileSync(file, 'utf8')), texts);
  for (const fault of faults) console.error(fault);
  console.log(faults.length ? `${faults.length} figures to put right` : `The figures are the measured ones: ${file}`);
  process.exit(faults.length ? 1 : 0);
}
