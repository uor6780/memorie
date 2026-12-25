/* A headless shell and a small static server, shared by the tools and the checks. CHROME names the shell; no window is opened. */
import {spawn} from 'node:child_process';
import {createServer} from 'node:http';
import {existsSync, mkdtempSync, readFileSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {gzipSync} from 'node:zlib';
import {extname, join, normalize} from 'node:path';

const TYPES = {html:'text/html; charset=utf-8', js:'text/javascript; charset=utf-8', css:'text/css; charset=utf-8', svg:'image/svg+xml', png:'image/png', jpg:'image/jpeg', avif:'image/avif', webp:'image/webp'};
export const wait = ms => new Promise(r => setTimeout(r, ms));

/* Serves `root` under a subpath, compressed as the real server does. `extra` replaces files by name. A published folder gets
   the headers it asks for everywhere, except the one that would turn this plain local address into https. */
export async function serve(root, extra = {}) {
  const asked = existsSync(join(root, '_headers')) ? Object.fromEntries(readFileSync(join(root, '_headers'), 'utf8').split(/\n(?=\/)/)[0].split('\n').slice(1).filter(l => /^  [\w-]+: /.test(l) && !/^  Strict-Transport/.test(l)).map(l => { const i = l.indexOf(':'); return [l.slice(2,i), l.slice(i+2).replace('; upgrade-insecure-requests','')]; })) : {};
  const server = createServer((q, r) => {
    let p = normalize(decodeURIComponent(new URL(q.url, 'http://x').pathname)).replace(/^\/memorie\//, '').replace(/^\//, '') || 'index.html';
    try { const type = extname(p).slice(1), text = /html|js|css|svg/.test(type), body = extra[p] ? Buffer.from(extra[p]()) : readFileSync(join(root, p)), out = text ? gzipSync(body, {level:6}) : body;
      r.writeHead(200, {'content-type':TYPES[type] || 'application/octet-stream', 'content-length':out.length, 'cache-control':'no-store', ...asked, ...(text ? {'content-encoding':'gzip'} : {})}).end(out);
    } catch { r.writeHead(404).end(); }
  }).listen(0, '127.0.0.1');
  await new Promise(r => server.once('listening', r));
  return {url:`http://127.0.0.1:${server.address().port}/memorie/`, close:() => server.close()};
}

export async function shell(flags = ['--use-angle=metal']) {
  const CHROME = process.env.CHROME; if (!CHROME) { console.error('Set CHROME to a headless shell (npx playwright install chromium-headless-shell).'); process.exit(2); }
  const profile = mkdtempSync(join(tmpdir(), 'memorie-site-'));
  const chrome = spawn(CHROME, ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--no-first-run', '--hide-scrollbars', ...flags, 'about:blank'], {stdio:['ignore', 'ignore', 'pipe']});
  const port = await new Promise((ok, no) => { let t = ''; chrome.stderr.on('data', d => { t += d; const m = t.match(/ws:\/\/[^:]+:(\d+)\//); if (m) ok(m[1]); }); chrome.once('exit', () => no(new Error('The shell closed'))); });
  const ws = new WebSocket((await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(t => t.type === 'page').webSocketDebuggerUrl); await new Promise(r => { ws.onopen = r; });
  let id = 0; const calls = new Map(), heard = new Set();
  ws.onmessage = e => { const m = JSON.parse(e.data); if (m.id) { const [ok, no] = calls.get(m.id); calls.delete(m.id); m.error ? no(new Error(m.error.message)) : ok(m.result); } else for (const f of heard) f(m); };
  const cdp = (method, params = {}) => new Promise((ok, no) => { calls.set(++id, [ok, no]); ws.send(JSON.stringify({id, method, params})); });
  const js = async expression => { const r = await cdp('Runtime.evaluate', {expression, awaitPromise:true, returnByValue:true}); if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text); return r.result.value; };
  const until = async (what, ms = 15000) => { const end = Date.now()+ms; while (!await js(what).catch(() => false)) { if (Date.now() > end) throw new Error('Never came: '+what); await wait(25); } };
  await cdp('Page.enable'); await cdp('Runtime.enable'); await cdp('Network.enable');
  return {cdp, js, until, hear:f => { heard.add(f); return () => heard.delete(f); },
    size:(width, height, deviceScaleFactor = 2, mobile = false) => cdp('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor, mobile}),
    media:(theme, calm = false) => cdp('Emulation.setEmulatedMedia', {features:[{name:'prefers-color-scheme', value:theme}, {name:'prefers-reduced-motion', value:calm ? 'reduce' : 'no-preference'}]}),
    shot:async (o = {format:'png'}) => Buffer.from((await cdp('Page.captureScreenshot', o)).data, 'base64'),
    close:async () => { chrome.kill(); await new Promise(r => chrome.once('exit', r)); rmSync(profile, {recursive:true, force:true, maxRetries:5}); }};
}
