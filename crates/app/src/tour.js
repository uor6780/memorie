// Injected before the page by `--check --tour`. It walks the interface as a person would and measures it.
(() => {
'use strict';
const post = result => window.ipc.postMessage(JSON.stringify({cmd: 'checked', result}));
const $ = s => document.querySelector(s), $$ = s => [...document.querySelectorAll(s)];
const sleep = ms => new Promise(done => setTimeout(done, ms));
const cut = v => String(v?.stack || v?.message || v).slice(0, 400);
const nextFrame = window.requestAnimationFrame.bind(window);
const frame = () => Promise.race([new Promise(done => nextFrame(done)), sleep(250)]);

/* ---------- What goes wrong ---------- */
let errors = [], lost = 0;
const fault = text => { if (errors.length < 5) errors.push(text); };
for (const level of ['error', 'warn']) {
  const own = console[level].bind(console);
  console[level] = (...words) => { fault(`console.${level}: ${words.map(cut).join(' ')}`); own(...words); };
}
addEventListener('error', e => fault(e.message ? `${e.message} (${(e.filename || '').split('/').pop()}:${e.lineno}:${e.colno})` : `cannot load ${e.target?.src || e.target?.href}`), true);
addEventListener('unhandledrejection', e => fault(`unhandled: ${cut(e.reason)}`));

/* WebKit has no long task entries: the longest gap between two timers is how long the page was blocked. */
// The time this file takes to look at the drawings is left out.
let probing = 0, block = 0, beat = performance.now(), gap = 0, frameAt = 0;
const pulse = new MessageChannel();
pulse.port1.onmessage = () => { const now = performance.now(); block = Math.max(block, now-beat); beat = now; setTimeout(() => pulse.port2.postMessage(0), 1); };
pulse.port2.postMessage(0);
nextFrame(function tick(now) { if (frameAt) gap = Math.max(gap, now-frameAt); frameAt = now; nextFrame(tick); });

/* ---------- Canvases ---------- */
const drawings = new Set(), getContext = HTMLCanvasElement.prototype.getContext;
HTMLCanvasElement.prototype.getContext = function (kind, ...rest) {
  const context = getContext.call(this, kind, ...rest);
  if (String(kind).startsWith('webgl')) {
    if (!context) fault(`no ${kind} context`);
    else if (!drawings.has(this)) {
      drawings.add(this);
      // The page itself drops the context of a canvas it has already taken away.
      this.addEventListener('webglcontextlost', () => { if (this.isConnected) lost++; else drawings.delete(this); });
    }
  }
  return context;
};
const probe = document.createElement('canvas'); probe.width = 96; probe.height = 64;
const pen = getContext.call(probe, '2d', {willReadFrequently: true});
const onScreen = () => [...drawings].filter(c => { const r = c.isConnected && c.checkVisibility() && c.getBoundingClientRect(); return r && r.width > 20 && r.height > 20 && r.right > 0 && r.bottom > 0 && r.left < innerWidth && r.top < innerHeight; });
// How many different pixels a canvas has. It only answers right after a drawing, in the same frame.
const pixels = canvas => { pen.clearRect(0, 0, 96, 64); pen.drawImage(canvas, 0, 0, 96, 64); const d = new Uint32Array(pen.getImageData(0, 0, 96, 64).data.buffer), first = d[0]; let n = 0; for (const v of d) if (v !== first) n++; return n; };
let sampling = null;
window.requestAnimationFrame = run => nextFrame(now => { 
  run(now); if (!sampling) return; const start = performance.now();
  for (const c of onScreen()) if (!(sampling.get(c) >= 4)) sampling.set(c, pixels(c));
  const took = performance.now()-start; probing += took; beat += took; frameAt += took;
});
const stir = () => window.dispatchEvent(new KeyboardEvent('keydown', {key: 'Shift', bubbles: true}));
// Nothing moves an animation in a page that is not on screen, so each one is taken to its end.
const settle = () => { for (const a of document.getAnimations()) try { a.finish(); } catch { a.cancel(); } };
const opacity = el => { let o = 1; for (let e = el; e; e = e.parentElement) o *= +getComputedStyle(e).opacity; return o; };
// Waits until every canvas on screen has drawn something. Gives the pixels of each one.
async function drawn(limit) {
  // A drawing that rests is asked for one more picture.
  stir(); document.dispatchEvent(new Event('memorierest'));
  sampling = new Map(); const end = performance.now()+limit; let got;
  do { await sleep(8); got = onScreen().map(c => sampling.get(c) || 0); } while ((!got.length || got.some(n => n < 4)) && performance.now() < end);
  sampling = null; return got;
}

/* ---------- The map ---------- */
let map = null, nodes = [];
let mount; Object.defineProperty(window, 'MemorieMap3D', {configurable: true, get: () => mount, set: module => { mount = {...module, mount: (host, scene, ...rest) => { const made = module.mount(host, scene, ...rest); if (made) { map = made; nodes = scene.nodes || []; } return made; }}; }});
const fire = (target, type, x, y, more) => target.dispatchEvent(new PointerEvent(type, {bubbles: true, cancelable: true, composed: true, pointerId: 1, pointerType: 'mouse', isPrimary: true, clientX: x, clientY: y, ...more}));
async function spot(kind) { // A node of that kind which nothing covers.
  const stage = $('#space').getBoundingClientRect();
  for (const node of nodes.filter(n => n.kind === kind)) {
    const at = map?.screen(node.id); if (!at) continue;
    const x = stage.left+at.x, y = stage.top+at.y;
    if ($('#space').contains(document.elementFromPoint(x, y))) return {id: node.id, x, y};
  }
  throw new Error(`no ${kind} can be reached on the map`);
}
// Waits until the camera has arrived. The slow drift goes on for ever, so a little movement is fine.
async function rest() {
  stir(); const places = () => nodes.slice(0, 5).map(n => map?.screen(n.id)).filter(Boolean);
  for (let last = places(), i = 0; i < 30; i++) { await sleep(60); const now = places(); if (now.length && now.length === last.length && now.every((p, i) => Math.hypot(p.x-last[i].x, p.y-last[i].y) < 1)) return; last = now; }
}
async function press(at) { const el = document.elementFromPoint(at.x, at.y); fire(el, 'pointermove', at.x, at.y); fire(el, 'pointerdown', at.x, at.y, {buttons: 1}); fire(el, 'pointerup', at.x, at.y); }

/* ---------- Steps ---------- */
// What WebKit drew, as a picture. It waits at most 3 s and is not measured.
let pictures = 0;
const snapshot = name => new Promise(done => {
  const late = setTimeout(() => done(false), 3000); window.memorieSnapped = saved => { clearTimeout(late); done(saved); };
  post({snapshot: `${String(++pictures).padStart(2, '0')}-${name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/-$/, '')}`});
}).then(saved => { if (!saved) post({step: `picture of ${name}`, skipped: 'WebKit gave none'}); });
const click = s => { const el = typeof s === 'string' ? $(s) : s; if (!el) throw new Error(`${s} is not there`); if (el.disabled) throw new Error(`${s} is disabled`); const r = el.getBoundingClientRect(); if (!r.width) throw new Error(`${s} is not visible`); const x = r.left+r.width/2, y = r.top+r.height/2; fire(el, 'pointerdown', x, y); fire(el, 'pointerup', x, y); el.click(); };
const side = id => `#list a[href="#project/${id}"]`;
const onHome = () => location.hash.replace('#home', '') === '' && !$('#home').hidden && $('#project').hidden && $$('#home a').length > 0;
const onProject = id => () => { const p = (window.MEMORIE || []).find(p => p.id === id); return location.hash === `#project/${id}` && !$('#project').hidden && $('#home').hidden && !$('#wait')?.checkVisibility() && document.title === `${p?.name}, Memorie` && $$('#space canvas').length > 0; };
// `ready` gets the page to where the step starts. It is not part of what is measured.
async function step(name, act, shown, ready) {
  errors = []; lost = 0; let from; await sleep(40); try { from = await ready?.(); } catch (error) { fault(`before the step: ${error.message}`); } block = gap = probing = 0; beat = performance.now();
  const start = performance.now(), out = {step: name}; let end = start+15000;
  try {
    const wanted = await act(from) || shown;
    while (!wanted()) { if (performance.now() > end) throw new Error('not shown after 15 s'); await frame(); }
    { const got = await drawn(3000); out.canvases = got; if (!got.length || got.some(n => n < 4)) throw new Error(`blank canvas (${got})`); }
    await frame(); await frame(); out.ms = Math.round(performance.now()-start-probing);
    await sleep(450); // What follows the first picture counts too.
    if (!wanted()) throw new Error('it was shown and then went away');
  } catch (error) { fault(`step: ${error.message}`); out.ms ??= Math.round(performance.now()-start); }
  settle(); const clear = Math.max(...onScreen().map(opacity)); if (clear < .9) fault(`the drawing stays see-through (${clear})`); // The light behind the map is faint on purpose.
  out.block = Math.round(block); out.frame_gap = Math.round(gap); out.lost = lost; out.contexts = [...drawings].filter(c => c.isConnected).length;
  out.errors = errors; post(out);
  await snapshot(name);
}
async function tour() {
  const ids = window.MEMORIE.map(p => p.id);
  // The map is walked in a project with folders, when there is one.
  const foldered = p => window.MemorieFormat.read(p.raw).files.some(f => f.dir), first = (window.MEMORIE.find(foldered) || window.MEMORIE[0]).id, second = ids.find(id => id !== first) || first;
  await step('home', () => { location.hash = 'home'; stir(); }, onHome);
  for (const [i, id] of ids.entries()) await step(`open project ${i+1} (first time)`, () => click(side(id)), onProject(id));
  const last = ids.at(-1), before = ids.at(-2);
  await step('back', () => click('#back'), before ? onProject(before) : onHome);
  await step('forward', () => click('#next'), onProject(last));
  await step('home link', () => click('nav a.home'), onHome);
  const field = () => { const el = [...$$('main input'), $('#q')].find(e => e.checkVisibility() && !e.disabled); if (!el) throw new Error('there is no search field'); return el; };
  const type = text => { const el = field(); el.focus(); el.value = text; el.dispatchEvent(new InputEvent('input', {bubbles: true, data: text})); };
  const name = window.MEMORIE.find(p => p.id === second).name, cards = () => $$('#home a[href^="#project/"]').filter(a => a.checkVisibility()).map(a => a.getAttribute('href'));
  await step('search on home', () => type(name), () => cards()[0] === `#project/${second}` && cards().length === window.MEMORIE.filter(p => p.name.toLowerCase().includes(name.toLowerCase())).length);
  await step('Enter opens the first', () => { field().dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true, cancelable: true})); }, onProject(second));
  await step('home link again', () => click('nav a.home'), () => onHome() && cards().length === ids.length);
  await step('home tile', () => click(`#home a[href="#project/${first}"]`), onProject(first));
  await step('project to project', () => click(side(second)), onProject(second));
  await step('10 quick clicks', async () => { for (let i = 0; i < 10; i++) { click(side(i % 2 ? first : second)); await sleep(45); } }, onProject(first));
  let folder, all; const there = kind => async () => { await rest(); return spot(kind); };
  if (foldered(window.MEMORIE.find(p => p.id === first))) {
    await step('hover a folder', at => { fire(document.elementFromPoint(at.x, at.y), 'pointermove', at.x, at.y); }, () => !$('#tip').hidden && $('#tip').textContent.length > 0, there('folder'));
    await step('close a folder', async at => { folder = at.id; all = nodes.length; await press(at); }, () => nodes.length < all, there('folder'));
    await step('open the folder again', press, () => nodes.length >= all, async () => { await rest(); const stage = $('#space').getBoundingClientRect(), at = map.screen(folder); return {x: stage.left+at.x, y: stage.top+at.y}; });
  } else post({step: 'folders', skipped: 'no project has folders'});
  await step('select a file', press, () => !$('#panel').hidden && !!$('#panel h1'), there('file'));
  await step('close the card', () => click('#panel .close'), () => $('#panel').hidden);
  if (!$('#errors').disabled) {
    await step('errors open', () => click('#errors'), () => !$('#failing').hidden);
    await step('errors close', () => click('#errors'), () => $('#failing').hidden);
  } else post({step: 'errors', skipped: 'this project has no errors'});
  const key = () => { window.dispatchEvent(new KeyboardEvent('keydown', {key: 'b', metaKey: true, bubbles: true, cancelable: true})); };
  await step('close the sidebar', key, () => document.body.classList.contains('folded') && !$('#unfold').hidden);
  await step('open the sidebar', key, () => !document.body.classList.contains('folded') && $('#unfold').hidden);
  const isDark = () => matchMedia('(prefers-color-scheme: dark)').matches, theme = () => { const was = isDark(); click('#theme'); return () => isDark() !== was; };
  await step('the other theme on the map', theme, null);
  await step('the other theme on home', () => { location.hash = 'home'; }, onHome);
  await step('the first theme again', theme, null);
  await step('back to the project', () => { location.hash = `project/${first}`; }, onProject(first));
  const size = (w, h) => () => { const was = innerWidth; post({resize: [w, h]}); return () => innerWidth !== was && $$('#space canvas').every(c => Math.abs(c.getBoundingClientRect().width-$('#space').clientWidth) < 2); };
  await step('smaller window', size(900, 600), null);
  await step('larger window', size(1240, 800), null);
  await step('welcome', () => click('#open'), () => location.hash === '#welcome' && !$('#start').hidden && $('#start').checkVisibility());
  await step('back from welcome', () => click('#back'), onProject(first));
}
let started = false;
window.memorieTour = () => { if (started) return; started = true; (async () => {
  await sleep(300);
  try { await tour(); post({done: true, frames: window.memorieUnseen?.frames, hidden: window.memorieUnseen?.hidden}); } catch (error) { post({done: true, error: cut(error)}); }
})(); };
})();
