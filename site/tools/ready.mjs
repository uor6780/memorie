/* Makes the page with the measured figures, checked and ready to deploy, in one step:
   node site/tools/ready.mjs https://address folder
   The downloads are those the address serves now, so nothing else changes. When the figures move the pile, its pictures are
   drawn again in site/still, to be committed. With https://sample.invalid and --figures file it tries another result. */
import {execFileSync} from 'node:child_process';
import {cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {figures, newest, sheets} from './figures.mjs';

const args = process.argv.slice(2), after = f => { const i = args.indexOf(f); return i < 0 ? undefined : args.splice(i,2)[1]; }, sample = after('--figures'), live = after('--from'), [address, out] = args;
if (!address || !out) { console.error('Usage: ready.mjs https://address folder [--from https://live] [--figures sample.json]'); process.exit(2); }
const site = join(import.meta.dirname, '..'), work = mkdtempSync(join(tmpdir(), 'memorie-ready-')), got = join(work, 'downloads'), still = join(work, 'still'), extra = sample ? ['--figures', sample] : [];
const run = (file, ...rest) => execFileSync(process.execPath, [join(site, file), ...rest], {stdio:'inherit'});
try {
  mkdirSync(got); const want = sheets(figures(sample)); cpSync(join(site, 'still'), still, {recursive:true});
  await Promise.all(['Memorie.dmg', 'Memorie.dmg.sha256', 'Memorie.tar.gz', 'Memorie.tar.gz.sha256', 'install.sh'].map(async name => { const r = await fetch(`${live || address}/${name}`, {cache:'no-store'}); if (!r.ok) throw new Error(`${name}: ${r.status}`); writeFileSync(join(got, name), Buffer.from(await r.arrayBuffer())); }));
  cpSync(join(site, '../llms.txt'), join(got, 'llms.txt'));
  if (JSON.parse(readFileSync(join(still, 'two.json'), 'utf8')).sheets !== want) run('tools/stills.mjs', 'two', '--to', still, ...extra);
  run('tools/publish.mjs', address, out, '--downloads', got, '--still', still, ...extra);
  if (figures(sample)) run('../scripts/check-figures.mjs', sample || newest(), join(out, 'index.html'));
  run('test/check.mjs', '--only', 'quick', '--folder', out, '--shots', out.replace(/\/$/, '')+'-shots', ...extra);
  if (!sample) cpSync(still, join(site, 'still'), {recursive:true});
  console.log(`Ready to deploy: ${out}`);
} finally { rmSync(work, {recursive:true, force:true}); }
