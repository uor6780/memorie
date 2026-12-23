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
    await camera({x:10, y:70, dist:.7, yaw:.14, pitch:-.1}); light(dark ? .75 : .8); fade('linear-gradient(to bottom,transparent 226px,#000 335px)');
    say('Your coding agents stop relearning your project', 'One shared memory, drawn as a map of your code.', 'left:44px;top:34px;width:640px', true);
  },
  async 'shared-memory'() {
    await room('left:0;top:120px;width:900px;height:480px');
    await card('src/sync/merge.ts', 'left:40px;top:148px;transform:scale(1.4)');
    await camera({x:-101, y:-335, dist:.36}); press('#never-lose-an-edit'); await redraw(); await wait(300); light(dark ? .55 : .6); fade('linear-gradient(to bottom,transparent 6px,#000 70px)');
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
    await camera({x:-305, y:8, dist:.86}); press('src/sync/engine.ts'); await redraw(); $('#panel .flow').click(); await wait(600); light(dark ? .62 : .6, 'linear-gradient(to right,transparent 15%,#000 60%)');
    fade('linear-gradient(to right,transparent 330px,#000 400px)');
    keep('left:40px;top:172px;transform:scale(1.42)'); hide();
    say('Follow a feature from file to file', '', 'left:40px;top:34px;width:340px');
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
