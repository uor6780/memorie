/* Rebuilds the README images: node design/readme/render.mjs [scene ...] [--light|--dark]
   Every image is the real interface (ui/) with fictional projects, laid out by scenes.js and scenes.css and
   photographed by a headless shell. CHROME names the shell. The scene 'result' draws the newest
   bench/results/<version>.json and also writes its words in README.md. To try it with other figures, RESULT names a file
   and OUT a folder for the images; README.md is then left alone. */
import {spawn} from 'node:child_process';
import {createServer} from 'node:http';
import {mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, normalize} from 'node:path';
import {result, writeReadme} from './result.mjs';

const HERE = import.meta.dirname, UI = join(HERE, '../../ui'), OUT = process.env.OUT || join(HERE, '../../docs/images/readme'), SCALE = 3.2, WIDTH = 900;
const HEIGHT = {hero:760, result:640, 'shared-memory':600, 'inside-a-file':620, 'every-project':680, 'follow-a-flow':600};
const CHROME = process.env.CHROME; if (!CHROME) { console.error('Set CHROME to a headless shell (npx playwright install chromium-headless-shell).'); process.exit(2); }
const args = process.argv.slice(2), only = args.filter(a => !a.startsWith('--')), themes = ['light', 'dark'].filter(t => !args.some(a => a.startsWith('--')) || args.includes('--'+t));
const wanted = only.length ? only : Object.keys(HEIGHT), figures = wanted.includes('result') ? result() : null, names = wanted.filter(n => n !== 'result' || figures);
if (process.env.RESULT && !process.env.OUT) { console.error('RESULT is only for trying the picture. Set OUT too.'); process.exit(2); }
if (names.length < wanted.length) console.log('Nothing measured, or no saving: README.md gets no result.');
const read = p => readFileSync(p, 'utf8'), wait = ms => new Promise(r => setTimeout(r, ms));

/* The interface limits its drawings to what a screen needs. A large print needs more dots, and nothing else changes,
   except the dark map: it takes GitHub's own dark background, so the picture has no visible edge. A text that is gone stops the script. */
const swap = (file, pairs) => pairs.reduce((s, [a, b]) => { if (!s.includes(a)) throw new Error(`${file} no longer has: ${a}`); return s.replaceAll(a, b); }, read(join(UI, file)));
const files = {
  'index.html':() => swap('index.html', [['</head>', '<link rel="stylesheet" href="scenes.css"></head>'], ['<script src="app.js"></script>', '<script src="scenes.js"></script><script src="app.js"></script>']]),
  'data.js':() => read(join(UI, 'test/data.js'))+'\n'+read(join(HERE, 'projects.js')),
  'map3d.js':() => swap('map3d.js', [["bg:'#101214'", "bg:'#0d1117'"], ['Math.min(4096,', 'Math.min(8192,'], ['k = 6.5;', 'k = 13;']]),
  'home.js':() => swap('home.js', [['px = Math.min(devicePixelRatio || 1, 2)', 'px = window.AIR_DOTS || 2'], ['Math.min(window.devicePixelRatio || 1, cap, Math.sqrt(14e6 / Math.max(1, W * tall)), 8192 / Math.max(1, tall, W))', '(window.HOME_DOTS || 2)']]),
  'scenes.js':() => `window.RESULT = ${JSON.stringify(figures)};\n`+read(join(HERE, 'scenes.js')), 'scenes.css':() => read(join(HERE, 'scenes.css'))};
const TYPES = {html:'text/html', js:'text/javascript', css:'text/css', png:'image/png'};
const server = createServer((q, r) => { const p = normalize(new URL(q.url, 'http://x').pathname).slice(1) || 'index.html'; try { const body = files[p] ? files[p]() : read(join(UI, p)); r.writeHead(200, {'content-type':TYPES[p.split('.').pop()]+(p.endsWith('.png') ? '' : '; charset=utf-8')}).end(body); } catch (e) { if (p !== 'favicon.ico') console.error(e.message); r.writeHead(404).end(); } }).listen(0, '127.0.0.1');
await new Promise(r => server.once('listening', r));

const profile = mkdtempSync(join(tmpdir(), 'memorie-readme-'));
const chrome = spawn(CHROME, ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--no-first-run', '--use-angle=metal', 'about:blank'], {stdio:['ignore', 'ignore', 'pipe']});
const port = await new Promise((ok, no) => { let t = ''; chrome.stderr.on('data', d => { t += d; const m = t.match(/ws:\/\/[^:]+:(\d+)\//); if (m) ok(m[1]); }); chrome.once('exit', () => no(new Error('The shell closed'))); });
const ws = new WebSocket((await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(t => t.type === 'page').webSocketDebuggerUrl); await new Promise(r => { ws.onopen = r; });
let id = 0, bad = 0; const calls = new Map();
ws.onmessage = e => { const m = JSON.parse(e.data); if (m.id) { const [ok, no] = calls.get(m.id); calls.delete(m.id); m.error ? no(new Error(m.error.message)) : ok(m.result); } if (m.method === 'Runtime.exceptionThrown') { bad++; console.error(m.params.exceptionDetails.exception?.description); } };
const cdp = (method, params = {}) => new Promise((ok, no) => { calls.set(++id, [ok, no]); ws.send(JSON.stringify({id, method, params})); });
const js = async expression => { const r = await cdp('Runtime.evaluate', {expression, awaitPromise:true, returnByValue:true}); if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description); return r.result.value; };

let big = null; files['big.png'] = () => big;
async function reduce(png, w, h) { big = png; await cdp('Page.navigate', {url:`http://127.0.0.1:${server.address().port}/rest.js`}); await wait(200);
  const url = await js(`(async () => { const b = await createImageBitmap(await (await fetch('big.png')).blob(), {resizeWidth:${w}, resizeHeight:${h}, resizeQuality:'high'}), c = document.createElement('canvas'); c.width = ${w}; c.height = ${h}; c.getContext('2d').drawImage(b,0,0); return c.toDataURL('image/webp',.9); })()`); return Buffer.from(url.split(',')[1], 'base64'); }
await cdp('Page.enable'); await cdp('Runtime.enable'); mkdirSync(OUT, {recursive:true});
try {
  for (const name of names) for (const theme of themes) {
    const fine = name === 'every-project' ? 2 : 1; /* a tilted page is taken at twice the size and reduced, so its thin lines stay smooth */
    await cdp('Emulation.setDeviceMetricsOverride', {width:WIDTH, height:HEIGHT[name], deviceScaleFactor:SCALE*fine, mobile:false});
    await cdp('Emulation.setEmulatedMedia', {features:[{name:'prefers-color-scheme', value:theme}, {name:'prefers-reduced-motion', value:'reduce'}]});
    await cdp('Page.navigate', {url:'about:blank'}); await cdp('Page.navigate', {url:`http://127.0.0.1:${server.address().port}/index.html?scene=${name}${name === 'every-project' ? '#home' : '#project/driftmap'}`});
    for (let i = 0; !await js('document.readyState === "complete" && !!window.compose').catch(() => false); i++) { if (i > 300) throw new Error('The page did not start'); await wait(50); }
    await js('compose()'); await wait(400);
    let data = Buffer.from((await cdp('Page.captureScreenshot', fine === 1 ? {format:'webp', quality:92} : {format:'png'})).data, 'base64'); if (fine > 1) data = await reduce(data, WIDTH*SCALE, HEIGHT[name]*SCALE); writeFileSync(join(OUT, `${name}-${theme}.webp`), data);
    console.log(`${name}-${theme}.webp ${WIDTH*SCALE}x${HEIGHT[name]*SCALE} ${(data.length/1e6).toFixed(2)} MB`);
  }
} finally { chrome.kill(); await new Promise(r => chrome.once('exit', r)); server.close(); rmSync(profile, {recursive:true, force:true, maxRetries:5}); }
if (wanted.includes('result') && !process.env.OUT && !bad) writeReadme(figures);
process.exit(bad ? 1 : 0);
