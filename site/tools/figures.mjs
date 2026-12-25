/* The measured figures of the page. index.html holds {{names}}; the values come from the newest bench/results/<version>.json,
   so no figure is typed by hand. `task` follows "Measured on", as in "one large task shared by six subagents". Its counts are sums over every run of a side, the failed ones too.
   Without a result, or without a saving, the page keeps the words and the drawing that claim no figure. */
import {existsSync, readFileSync, readdirSync} from 'node:fs';
import {join} from 'node:path';

const RESULTS = join(import.meta.dirname, '../../bench/results'), ALL = 95; /* sheets in the tall pile */
const whole = n => n.toLocaleString('en-US'), order = (a,b) => a.localeCompare(b, 'en', {numeric:true});
export const short = n => { const [d,u] = n >= 999.5e6 ? [1e9,'B'] : n >= 999500 ? [1e6,'M'] : [1e3,'k'], v = n/d; return (v < 99.95 ? v.toFixed(1).replace(/\.0$/, '') : v.toFixed(0))+u; };
export const newest = () => { const all = existsSync(RESULTS) ? readdirSync(RESULTS).filter(f => /^\d+\.\d+\.\d+\.json$/.test(f)).sort(order) : []; return all.length ? join(RESULTS, all.at(-1)) : null; };

/* `file` is another result to try the page with; what is published always uses the newest real one */
export function figures(file = newest()) {
  if (!file) return null;
  const r = JSON.parse(readFileSync(file, 'utf8')), a = r.without, b = r.with, no = why => { throw new Error(`${file}: ${why}`); };
  for (const [name,s] of [['without',a],['with',b]]) { if (!s) no(`"${name}" is missing`); for (const k of ['runs','tokens','passed','checks']) if (!Number.isSafeInteger(s[k]) || s[k] < (k === 'passed' ? 0 : 1)) no(`${name}.${k} must be a whole number`); if (s.passed > s.checks) no(`${name} passed more checks than it has`); }
  for (const k of ['version','model','agent','task']) if (typeof r[k] !== 'string' || !r[k] || /[<>&"{}]/.test(r[k])) no(`"${k}" must be plain text`);
  if (a.runs !== b.runs) no('both sides need the same number of runs, or their sums do not compare');
  const saved = a.tokens-b.tokens, percent = Math.round(100*saved/a.tokens); 
  if (r.saved != null && r.saved !== saved) no('its "saved" is not without minus with'); if (r.percent != null && Math.round(r.percent) !== percent) no('its "percent" is not saved out of without');
  if (percent < 1) return null;
  const model = r.model.replace(/^claude-([a-z]+)-(\d+)-(\d+)$/, (_, n, x, y) => `Claude ${n[0].toUpperCase()+n.slice(1)} ${x}.${y}`);
  return {without:short(a.tokens), with:short(b.tokens), saved:short(saved), percent, sheets:`${ALL} ${Math.max(1,Math.min(ALL-1,Math.round(ALL*b.tokens/a.tokens)))}`,
    exactWithout:whole(a.tokens), exactWith:whole(b.tokens), runs:a.runs === 1 ? 'one run' : `${a.runs} runs`, passed:`${b.passed} of ${b.checks}`, passedWithout:`${a.passed} of ${a.checks}`, model, version:r.version, task:r.task, agent:r.agent};
}
const only = (page, keep, drop) => page.replace(new RegExp(`\\s*<!--${drop}-->[^]*?<!--/${drop}-->`, 'g'), '').replace(new RegExp(`\\s*<!--/?${keep}-->`, 'g'), '');
export const sheets = f => f ? f.sheets : '95 16';
export const fill = (page, f) => (f ? only(page, 'measured', 'unmeasured') : only(page, 'unmeasured', 'measured')).replace(/\{\{(\w+)\}\}/g, (_, k) => { if (!f && k === 'sheets') return sheets(f); if (f?.[k] == null) throw new Error(`The page asks for "${k}", which the result does not have`); return f[k]; });
