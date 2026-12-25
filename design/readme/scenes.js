/* Puts the real interface in place for each README image. render.mjs loads this just before app.js. */
(() => {
'use strict';
const name = new URLSearchParams(location.search).get('scene'), $ = s => document.querySelector(s), wait = ms => new Promise(r => setTimeout(r, ms));
document.documentElement.dataset.scene = name; window.memorieMapScale = 8; window.AIR_DOTS = devicePixelRatio*2.381; window.HOME_DOTS = devicePixelRatio;
let view = null; const mount = window.MemorieMap3D.mount;
window.MemorieMap3D.mount = (...a) => { view = mount(...a); return view; };
const until = async (f, what) => { for (let i = 0; i < 400; i++) { const v = f(); if (v) return v; await wait(30); } throw new Error('Never came: '+what); };
const redraw = async () => { document.dispatchEvent(new Event('memorierest')); await wait(180); };
/* the camera a person moves by dragging and scrolling, set to exact numbers; dist 1 shows the whole map */
async function camera({x = 0, y = 0, dist = 1, yaw = 0, pitch = 0}) { const o = view.leaveOff(), to = {x, y, dist:o.d0*dist, yaw, pitch}; for (const k in to) Object.assign(o.cam[k], {v:to[k], to:to[k], d:0}); await redraw(); }
/* aims at things of the map by name, wherever its layout puts them: their middle goes to `to`, and with `size` they fill that box */
const spot = id => { const all = view.leaveOff().nodes, s = view.screen(id ?? [...all.values()].find(m => m.n.kind === 'core').id), b = $('#space').getBoundingClientRect(); if (!s || !isFinite(s.x)) throw new Error('Not on the map: '+id); return [b.x+s.x, b.y+s.y]; };
async function aim(ids, to, {dist = 1, size, ...turn} = {}) {
  let x = 0, y = 0; const look = async (x, y) => { await camera({x, y, dist, ...turn}); const p = ids.map(spot), low = [0,1].map(k => Math.min(...p.map(q => q[k]))), high = [0,1].map(k => Math.max(...p.map(q => q[k]))); return {at:[0,1].map(k => (low[k]+high[k])/2), wide:[0,1].map(k => high[k]-low[k])}; };
  for (let i = 0; i < 4; i++) {
    let o = await look(x, y); if (size && i < 3) { dist *= Math.max(o.wide[0]/size[0], o.wide[1]/size[1]); o = await look(x, y); }
    const a = (await look(x+40, y)).at, b = (await look(x, y+40)).at, [p, q, r, s] = [a[0]-o.at[0], b[0]-o.at[0], a[1]-o.at[1], b[1]-o.at[1]].map(v => v/40), d = p*s-q*r, [u, v] = [to[0]-o.at[0], to[1]-o.at[1]];
    x += (s*u-q*v)/d; y += (p*v-r*u)/d;
  }
  await camera({x, y, dist, ...turn});
}
const press = id => { const n = document.querySelector(`#world .n[data-id="${id}"]`); if (!n) throw new Error('Not on the map: '+id); n.dispatchEvent(new KeyboardEvent('keydown', {key:'Enter', bubbles:true})); };
const light = (o, mask) => { const b = $('#space .layer > div > div'); b.style.setProperty('opacity', o, 'important'); $('#lightness').textContent = `#space .layer > div > div:first-child { opacity:${o}!important; ${mask ? `mask-image:${mask}; -webkit-mask-image:${mask};` : ''} }`; };
const dark = matchMedia('(prefers-color-scheme: dark)').matches;
function say(title, more, css, logo) { const d = document.createElement('div'); d.className = 'say'; d.style.cssText = css; d.innerHTML = `${logo ? $('.brand svg').outerHTML : ''}<h1></h1>${more ? '<p></p>' : ''}`; d.querySelector('h1').textContent = title; if (more) d.querySelector('p').textContent = more; $('main').append(d); return d; }
/* a real card of the interface, kept in place while another one is opened */
function keep(css) { const c = $('#panel').cloneNode(true); c.removeAttribute('id'); c.className += ' copy'; c.style.cssText = css; $('main').append(c); return c; }

/* opens a file or note as a click does, copies its card and closes it again */
async function card(id, css) { press(id); await redraw(); const c = keep(css); $('#panel .close').click(); await redraw(); return c; }

/* the part of the picture the map fills; words get the rest */
async function room(css) { $('#space').style.cssText = 'inset:auto;'+css; await wait(200); await redraw(); }
const hide = () => { $('#panel').style.opacity = 0; };

const fade = m => { $('#space').style.maskImage = m; };

const scenes = {
  async hero() {
    await room('left:0;top:0;width:900px;height:760px'); await card('#trees-block-the-signal', 'left:479px;top:520px;transform:scale(1.18)');
    await aim(['src/storage/store.ts', null], [430,500], {size:[900,310], yaw:.14, pitch:-.1}); light(dark ? .75 : .8); fade('linear-gradient(to bottom,transparent 226px,#000 335px)');
    say('Your coding agents stop relearning your project', 'One shared memory, drawn as a map of your code.', 'left:44px;top:34px;width:640px', true);
  },
  async 'shared-memory'() {
    await room('left:0;top:120px;width:900px;height:480px');
    await card('src/sync/merge.ts', 'left:40px;top:148px;transform:scale(1.4)');
    press('#never-lose-an-edit'); await redraw(); await wait(300); await aim(['#never-lose-an-edit', 'src/sync/queue.ts', 'docs/sync.md'], [620,262], {size:[420,150]}); light(dark ? .55 : .6); fade('linear-gradient(to bottom,transparent 6px,#000 70px)');
    keep('left:584px;top:388px;transform:scale(1.3)'); hide();
    say('What one agent learns, the next already knows', '', 'left:40px;top:32px;width:640px');
  },
  async 'inside-a-file'() {
    await room('left:0;top:0;width:900px;height:620px');
    await camera({x:135, y:-84, dist:.87}); press('src/sync/engine.ts'); await redraw(); await wait(400); light(dark ? .42 : .45);
    fade('linear-gradient(to right,transparent 450px,#000 620px),linear-gradient(to bottom,#000 462px,transparent 492px)');
    keep('left:482px;top:44px;transform:scale(1.8)'); hide();
    say('Open a file and see what agents learned', '', 'left:40px;top:490px;width:430px');
  },
  async 'follow-a-flow'() {
    await room('left:0;top:0;width:900px;height:600px');
    await aim(['src/ui/Recorder.tsx', 'src/trails/record.ts', 'src/sync/queue.ts', 'src/sync/engine.ts'], [655,310], {size:[330,390]}); press('src/sync/engine.ts'); await redraw(); $('#panel .flow').click(); await wait(600); light(dark ? .62 : .6, 'linear-gradient(to right,transparent 15%,#000 60%)');
    fade('linear-gradient(to right,transparent 330px,#000 400px)');
    keep('left:40px;top:172px;transform:scale(1.42)'); hide();
    say('Follow a feature from file to file', '', 'left:40px;top:34px;width:340px');
  },
  /* the site's own sign for tokens: sheets in a pile, and a pale outline where the ones no longer needed were. Both piles have one scale */
  async result() {
    const r = window.RESULT, H = 640, FLOOR = 556, TALL = 312, all = 52, [whole, part] = r.sheets.split(' ').map(Number), few = Math.max(1, Math.min(all-1, Math.round(all*part/whole))), STEP = TALL/all;
    await room('left:0;top:120px;width:900px;height:520px'); await camera({dist:.62}); document.querySelectorAll('#space .layer > div > canvas').forEach(c => { c.style.display = 'none'; });
    $('#world').style.display = 'none'; light(dark ? .5 : .55); fade('linear-gradient(to bottom,transparent 60px,#000 300px)');
    const ink = dark ? {fill:'#34383b', side:'#85898d', line:'#7d8388', gone:'#a7adb2'} : {fill:'#ffffff', side:'#23282b', line:'#b9bfc3', gone:'#7d848a'};
    const corners = (x, i) => { const s = (i*37%7-3)*.55; return [[-88,-13],[30,-43],[88,13],[-30,43]].map(([a,b]) => [x+a+s, FLOOR-i*STEP+b]); };
    const shape = p => `M${p.map(q => q.map(v => v.toFixed(1)).join(' ')).join('L')}Z`;
    const solid = (x, i) => `<path d="${shape(corners(x, i))}" fill="${ink.fill}" stroke="${ink.side}" stroke-width="1" stroke-linejoin="round"/>`;
    const ghost = (x, i) => `<path d="${shape(corners(x, i))}" stroke="${ink.gone}" stroke-width=".9" stroke-linejoin="round" opacity="${dark ? .5 : .55}"/>`;
    const writing = (x, i) => { const [a, b, , d] = corners(x, i), at = (s, t) => [0,1].map(n => a[n]+(b[n]-a[n])*s+(d[n]-a[n])*t).join(' '); return [.8,.62,.8,.46].map((end, k) => `<path d="M${at(.18, .22+k*.17)}L${at(end, .22+k*.17)}" stroke="${ink.line}" stroke-width="3.2" stroke-linecap="round"/>`).join(''); };
    const pile = (x, n) => `<ellipse cx="${x}" cy="${FLOOR+18}" rx="106" ry="36" fill="#000" opacity="${dark ? .55 : .2}" filter="url(#soft)"/>`+Array.from({length:n}, (_, i) => solid(x, i)).join('')+writing(x, n-1)+Array.from({length:all-n}, (_, i) => ghost(x, n+i)).join('');
    const left = 134, right = 502, y = i => FLOOR-i*STEP, svg = document.createElement('div'); svg.style.cssText = 'position:absolute;inset:0;z-index:6';
    svg.innerHTML = `<svg viewBox="0 0 900 ${H}" width="900" height="${H}" fill="none"><defs><filter id="soft" x="-30%" y="-60%" width="160%" height="220%"><feGaussianBlur stdDeviation="8"/></filter></defs>${pile(left, all)}${pile(right, few)}</svg>`; $('main').append(svg);
    const words = (x, top, kind, lines) => { const d = document.createElement('div'); d.className = 'say count '+kind; d.style.cssText = `left:${x}px;top:${top}px`; lines.forEach((l, i) => { const e = document.createElement(i ? 'span' : 'b'); e.textContent = l; d.append(e); }); $('main').append(d); return d; };
    say('The same task, with fewer tokens', r.task, 'left:44px;top:34px;width:812px');
    words(left+108, (y(all)+FLOOR)/2-32, '', [r.without, 'without Memorie']);
    const big = words(right+108, y(all)-22, 'most', [r.percent+'%', 'fewer tokens', r.saved+' saved']);
    words(right+108, Math.min(H-110, Math.max((y(few)+FLOOR)/2-32, big.offsetTop+big.offsetHeight+22)), '', [r.with, 'with Memorie']);
  },
  async 'every-project'() {
    say('Every project keeps its own memory', '', 'left:44px;top:36px;width:440px');
  }
};
window.compose = async () => {
  const s = document.createElement('style'); s.id = 'lightness'; document.head.append(s);
  if (name === 'every-project') await until(() => document.querySelectorAll('.hc-card').length === 6, 'the projects'); else { await until(() => view && $('#world .core'), 'the map'); await view.ready; }
  await wait(500); await scenes[name](); await wait(200);
};
})();
