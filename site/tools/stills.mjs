/* Rebuilds the pictures: node site/tools/stills.mjs [two] [--to folder] [--figures file]
   With `two`, only the last frame, whose pile follows the measured figures.
   They are the live scene itself, held still: the page's first and last frames (still/), the social preview and the touch icon.
   Needs CHROME (a headless shell) and python3 with Pillow, which writes the AVIF files without metadata. */
import {execFileSync} from 'node:child_process';
import {mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {serve, shell, wait} from './shell.mjs';
import {figures, fill, sheets} from './figures.mjs';

const args = process.argv.slice(2), after = f => { const i = args.indexOf(f); return i < 0 ? undefined : args[i+1]; }, last = args[0] === 'two', shown = figures(after('--figures'));
const SITE = join(import.meta.dirname, '..'), tmp = mkdtempSync(join(tmpdir(), 'memorie-stills-')), STILL = after('--to') || join(SITE, 'still'), site = await serve(SITE, {'index.html':() => fill(readFileSync(join(SITE, 'index.html'), 'utf8'), shown)}), b = await shell();
const save = (png, to, w, h, how) => { const from = join(tmp, 'x.png'); writeFileSync(from, png); execFileSync('python3', ['-I', '-c', `import sys\nfrom PIL import Image\ni=Image.open(sys.argv[1]).convert('RGB').resize((${w},${h}),Image.LANCZOS)\nImage.frombytes('RGB',i.size,i.tobytes()).save(sys.argv[2],${how})`, from, to]); };
const open = async (w, h, theme) => { await b.size(w, h, 2); await b.media(theme); await b.cdp('Page.navigate', {url:'about:blank'}); await b.cdp('Page.navigate', {url:site.url}); await b.until('document.documentElement.classList.contains("live")'); };
const css = s => b.js(`document.head.append(Object.assign(document.createElement('style'),{textContent:${JSON.stringify(s)}}))&&0`);
mkdirSync(STILL, {recursive:true});
try {
  for (const theme of ['light', 'dark']) for (const [shape, w, h] of [['wide', 2400, 1000], ['tall', 880, 1100]]) {
    await open(w, h, theme); await css('section{visibility:hidden}*{transition:none!important}');
    for (const [name, p] of last ? [['two', 1]] : [['one', 0], ['two', 1]]) { await b.js(`memorieScene.still(${p})`); await wait(200); save(await b.shot(), join(STILL, `${name}-${shape}-${theme}.avif`), w, h, `quality=${name === 'one' ? 46 : 50},speed=2`); }
  }
  writeFileSync(join(STILL, 'two.json'), JSON.stringify({sheets:sheets(shown)})+'\n');
  if (!last) { await open(1200, 630, 'light'); await css('.act,.code,.stage img{display:none!important}.words{padding:44px 64px}.logo{width:200px}h1{font-size:70px;margin-top:34px}*{transition:none!important}'); await b.js('memorieScene.still(0)'); await wait(200); save(await b.shot(), join(SITE, 'social.jpg'), 1200, 630, 'quality=88,optimize=True');
  await b.size(180, 180, 4); await b.media('light'); await b.cdp('Page.navigate', {url:site.url+'icon.svg'}); await wait(200); await b.js(`document.documentElement.setAttribute('viewBox','-330 -400 1901 1901')`); await wait(100); save(await b.shot(), join(SITE, 'icon.png'), 180, 180, 'optimize=True'); }
} finally { await b.close(); site.close(); rmSync(tmp, {recursive:true, force:true}); }
