/* Draws the app icon: CHROMIUM=<a headless Chromium> node design/brand/icon.mjs
   Writes icon/<light|dark>-<pixels>.png here; scripts/bundle-macos.sh packs them into the icon files. They are committed,
   because the glass needs blurs and masks that the drawing tools of macOS do not have.
   The lines are the light behind the cards and the map (AIR_F in ui/home.js), traced as curves: its two fields, its colours
   and its strengths. The numbers are read from that file, and the script stops if its formulas are no longer these. */
import {execFileSync} from 'node:child_process';
import {mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';

const HERE = import.meta.dirname, ui = readFileSync(join(HERE, '../../ui/home.js'), 'utf8');
for (const line of [
  'q += .13*vec2(sin(q.y*1.9+uT*.17+uG.w), sin(q.x*1.4-uT*.13));',
  'a = dot(q,vec2(c,s))*.75, b = dot(q+uLean*.5,vec2(c,s))*.9',
  'vec2 v = q-S.xy; v = mat2(c,-s,s,c)*v; v.x *= uG.y;',
  'd = sqrt(dot(v,v)+.05), e = S.w*exp(-d*.75), h = d*uG.x-uT*.42+S.z + uG.w*v.y;',
  'a += e*sin(h); b += e*sin(h*1.06+.7);',
  'dot(ga,normalize(vec2(.5,.8)))*.16+.5',
  'l1 = hair(a*18.,.9*uPx), l2 = hair(b*18.,.7*uPx);',
  'k1 = film(a*.34+p.x*.1+uT*.012), k2 = film(b*.34+.22-p.y*.1+uT*.012);',
  'z = uBase + k1*k1*(.05+.42*fold*fold)',
  '(k1*l1*(.16+.8*fold) + k2*l2*(.1+.3*(1.-fold)))*quiet;',
  'z = mix(uBase, mix(vec3(1.),k1,.5), (.08+.5*fold*fold)',
  'z = mix(z, k1*.72, l1*(.2+.65*fold)*quiet);',
  'z = mix(z, k2*.8, l2*(.12+.3*(1.-fold))*quiet);',
]) if (!ui.includes(line)) throw new Error(`ui/home.js no longer has: ${line}`);
const read = name => Function(`return ${ui.match(new RegExp(`var ${name} = (\\[[\\s\\S]*?\\]);`))[1]}`)();
const base = theme => +ui.match(new RegExp(`${theme}: \\{ bg: (0x\\w+)`))[1];
const rgb = h => [h >> 16 & 255, h >> 8 & 255, h & 255].map(v => v/255);

/* One moment of that light, in the colours of the first film: teal, amber, red and blue. */
const [WAVE, STRETCH, TILT, TWIST] = read('WAVES')[0], FILM = read('FILMS')[0].map(rgb);
const scene = {time:40, sources:[[-1.1, .7, 0, .6], [.9, -.5, 2.4, .6]]};
const TILE = {at:100, size:824, corner:213}, half = TILE.size/2, C = Math.cos(TILT), S = Math.sin(TILT);
const film = x => { x = (x - Math.floor(x))*4; const i = Math.floor(x) % 4; let f = x-Math.floor(x); f = f*f*(3-2*f); return FILM[i].map((v, n) => v+(FILM[(i+1)&3][n]-v)*f); };

/* x and y go from -1 to 1 across the tile, y upwards */
function field(x, y) {
  const T = scene.time, qx = x+.13*Math.sin(y*1.9+T*.17+TWIST), qy = y+.13*Math.sin((x)*1.4-T*.13);
  let a = (qx*C+qy*S)*.75, b = (qx*C+qy*S)*.9;
  for (const [sx, sy, phase, power] of scene.sources) {
    const ux = qx-sx, uy = qy-sy, vx = (C*ux+S*uy)*STRETCH, vy = -S*ux+C*uy;
    const d = Math.sqrt(vx*vx+vy*vy+.05), e = power*Math.exp(-d*.75), h = d*WAVE-T*.42+phase+TWIST*vy;
    a += e*Math.sin(h); b += e*Math.sin(h*1.06+.7);
  }
  return [a, b];
}
function fold(x, y) {
  const e = 1e-3, gx = (field(x+e, y)[0]-field(x-e, y)[0])/2/e, gy = (field(x, y+e)[0]-field(x, y-e)[0])/2/e, n = Math.hypot(.5, .8);
  const f = Math.min(1, Math.max(0, (gx*.5+gy*.8)/n*.16+.5)); return f*f*(3-2*f);
}

/* The grid reaches a little past the tile, so no line ends inside it. */
const N = 132, REACH = 1.04, at = i => -REACH+2*REACH*i/N;
const grid = f => Array.from({length:N+1}, (_, j) => Array.from({length:N+1}, (_, i) => f(at(i), at(j))));
const A = grid((x, y) => field(x, y)[0]), B = grid((x, y) => field(x, y)[1]), F = grid(fold);
const px = p => [TILE.at+half+p[0]*half, TILE.at+half-p[1]*half], n1 = v => +v.toFixed(1);

/* The lines where a grid has the value `level`, joined end to end (marching squares) */
function trace(G, level, edge = 0) {
  const N = G.length-1, on = i => at(i-edge);
  const ends = new Map(), segments = [];
  const cut = (i, j, k, l) => { const u = G[j][i], v = G[l][k], t = (level-u)/(v-u); return {key:`${i},${j},${k},${l}`, p:[on(i)+(on(k)-on(i))*t, on(j)+(on(l)-on(j))*t]}; };
  for (let j = 0; j < N; j++) for (let i = 0; i < N; i++) {
    const q = [[i,j],[i+1,j],[i+1,j+1],[i,j+1]], up = q.map(([x, y]) => G[y][x] >= level), hits = [];
    for (let k = 0; k < 4; k++) { const m = (k+1)%4; if (up[k] !== up[m]) { const [o, r] = k < 2 ? [q[k], q[m]] : [q[m], q[k]]; hits.push(cut(...o, ...r)); } }
    for (let k = 0; k+1 < hits.length; k += 2) { const s = {a:hits[k], b:hits[k+1]}; segments.push(s); for (const h of [s.a, s.b]) ends.set(h.key, [...ends.get(h.key) || [], s]); }
  }
  const lines = [], used = new Set();
  for (const s of segments) {
    if (used.has(s)) continue; used.add(s);
    const line = [s.a, s.b];
    for (const front of [false, true]) for (;;) {
      const tip = front ? line[0] : line[line.length-1], next = ends.get(tip.key).find(o => !used.has(o)); if (!next) break;
      used.add(next); const p = next.a.key === tip.key ? next.b : next.a; front ? line.unshift(p) : line.push(p);
    }
    lines.push(line.map(h => h.p));
  }
  return lines;
}
/* Leaves out the points a straight line already passes within `off` pixels of */
function thin(line, off) {
  if (line.length < 3) return line;
  const [a, b] = [line[0], line[line.length-1]], dx = b[0]-a[0], dy = b[1]-a[1], len = Math.hypot(dx, dy); let most = 0, far = 0;
  for (let i = 1; i < line.length-1; i++) { const p = line[i], d = len < 1e-6 ? Math.hypot(p[0]-a[0], p[1]-a[1]) : Math.abs((p[0]-a[0])*dy-(p[1]-a[1])*dx)/len; if (d > most) { most = d; far = i; } }
  return most*half <= off ? [a, b] : [...thin(line.slice(0, far+1), off).slice(0, -1), ...thin(line.slice(far), off)];
}
/* A smooth curve through the points, given the ones before and after it */
function curve(line, before, after) {
  const p = line.map(px), get = i => i < 0 ? before ? px(before) : p[0] : i >= p.length ? after ? px(after) : p[p.length-1] : p[i];
  let d = `M${n1(p[0][0])} ${n1(p[0][1])}`;
  for (let i = 0; i+1 < p.length; i++) {
    const [o, a, b, c] = [get(i-1), p[i], p[i+1], get(i+2)], len = Math.hypot(b[0]-a[0], b[1]-a[1])/3;
    const lean = (u, v) => { const x = v[0]-u[0], y = v[1]-u[1], l = Math.hypot(x, y) || 1; return [x/l*len, y/l*len]; }, s = lean(o, b), e = lean(a, c);
    d += `c${[s[0], s[1], b[0]-a[0]-e[0], b[1]-a[1]-e[1], b[0]-a[0], b[1]-a[1]].map(n1).join(' ')}`;
  }
  return d;
}

/* The area where a grid is at least `level`, as one path; a low rim around the grid closes it */
function area(G, level) {
  const rim = Array(N+3).fill(-1e3), high = [rim, ...G.map(row => [-1e3, ...row, -1e3]), rim];
  return trace(high, level, 1).map(line => `M${thin(line, .4).map(p => px(p).map(n1).join(' ')).join('L')}Z`).join('');
}

const hex = c => '#'+c.map(v => Math.round(Math.min(1, Math.max(0, v))*255).toString(16).padStart(2, '0')).join('');
const levels = (G, step) => { const all = G.flat(), low = Math.min(...all), out = []; for (let k = Math.ceil(low/step); k*step < Math.max(...all); k++) out.push(k*step); return out; };
const mark = readFileSync(join(HERE, 'memorie-mark.svg'), 'utf8').match(/ d="([^"]+)"/)[1];

/* The outline of Apple's tile: its corners bend little by little (the continuous corner of macOS), not as a quarter circle. */
function outline({at, size, corner}) {
  const far = at+size, turn = [[1.52866, 0], [1.08849, 0], [.86841, 0], [.63149, .07491], [.37282, .16906], [.16906, .37282], [.07491, .63149], [0, .86841], [0, 1.08849], [0, 1.52866]];
  const at4 = [(u, v) => [far-u, at+v], (u, v) => [far-v, far-u], (u, v) => [at+u, far-v], (u, v) => [at+v, at+u]];
  return at4.map((put, i) => { const p = turn.map(([u, v]) => put(u*corner, v*corner).map(v => v.toFixed(2)).join(' ')); return `${i ? 'L' : 'M'}${p[0]}C${p.slice(1).join(' ')}`; }).join('')+'Z';
}

/* every: one line of the field in how many; wide: their width; line: their strength; tree: width of the mark;
   rim: width of the bright edge of the glass; edge: width of the bevel of the mark; bold: how much thicker the mark is, without its holes;
   view: how much of the drawing is shown, which at 16 pixels puts the edges of the tile on whole pixels */
function icon(dark, pixels, {every, wide, line, tree, rim, edge, bold = 0, view = 1024}) {
  const T = scene.time, ground = rgb(base(dark ? 'dark' : 'light')), defs = []; let body = '', lines = '';
  /* along one line the field stays the same, so its colour only changes with x (or y) */
  const paint = (color, upright) => {
    const id = `g${defs.length}`, [x1, y1] = px([-1, -1]), [x2, y2] = px([1, 1]);
    const stops = [0, 1, 2, 3, 4].map(i => `<stop offset="${i/4}" stop-color="${hex(color(i/2-1))}"/>`).join('');
    defs.push(`<linearGradient id="${id}" gradientUnits="userSpaceOnUse" x1="${x1}" y1="${y1}" x2="${upright ? x1 : x2}" y2="${upright ? y2 : y1}">${stops}</linearGradient>`); return `url(#${id})`;
  };
  const tint = a => paint(x => film(a*.34+x*.1+T*.012).map((k, n) => dark ? ground[n]+k*k*.47 : ground[n]+((1+k)/2-ground[n])*.58));
  body += `<rect width="1024" height="1024" fill="${tint(Math.min(...A.flat()))}"/>`;
  for (const a of levels(A, 1/18)) body += `<path fill="${tint(a+1/36)}" d="${area(A, a)}"/>`;
  /* the ground shows most where the field rises; elsewhere the tile's own colour covers it, in thin layers */
  const show = f => dark ? (.12+.42*f*f)/.54 : (.14+.5*f*f)/.64, low = F.map(r => r.map(f => -show(f))), steps = 16; let left = 1;
  for (let i = 0; i < steps; i++) { const now = 1-(i+.5)/steps; body += `<path fill="${hex(ground)}" fill-opacity="${(1-now/left).toFixed(3)}" d="${area(low, -(1-i/steps))}"/>`; left = now; }

  if (every) for (const v of levels(A, every/18)) {
    const stroke = paint(x => film(v*.34+x*.1+T*.012).map(k => dark ? .15+k*.85 : k*.72)); let d = '';
    for (const whole of trace(A, v)) {
      const run = thin(whole, .25), power = run.map(p => Math.round((.35+.65*fold(...p))*12));
      for (let i = 0; i+1 < run.length;) { let j = i+1; while (j+1 < run.length && power[j] === power[i]) j++;
        d += `<path stroke-opacity="${(power[i]/12).toFixed(2)}" d="${curve(run.slice(i, j+1), run[i-1], run[j+1])}"/>`; i = j; }
    }
    lines += `<g stroke="${stroke}">${d}</g>`;
  }
  const tile = outline(TILE), scale = tree/1241, far = TILE.at+TILE.size, id = n => `url(#${n})`;
  const fade = (name, to, stops) => defs.push(`<linearGradient id="${name}" gradientUnits="userSpaceOnUse" x1="${TILE.at}" y1="${TILE.at}" x2="${to === 'down' ? TILE.at : far}" y2="${far}">${stops.map(([at, color, alpha = 1]) => `<stop offset="${at}" stop-color="${color}" stop-opacity="${alpha}"/>`).join('')}</linearGradient>`);
  const blur = (name, by) => defs.push(`<filter id="${name}" filterUnits="userSpaceOnUse" x="0" y="0" width="1024" height="1024" color-interpolation-filters="sRGB"><feGaussianBlur stdDeviation="${by}"/></filter>`);
  /* light from above: the ground is brighter at the top and deeper at the bottom */
  fade('light', 'down', dark ? [[0, '#fff', .15], [.45, '#fff', 0], [.45, '#000', 0], [1, '#000', .5]] : [[0, '#fff', .62], [.5, '#fff', 0], [.5, '#4a5568', 0], [1, '#4a5568', .13]]);
  /* the glass catches the light at the top left, again at the bottom right, and hardly in between */
  fade('glint', '', dark ? [[0, '#fff', 1], [.16, '#fff', .8], [.34, '#fff', .4], [.5, '#fff', .08], [.66, '#fff', .22], [.86, '#fff', .62], [1, '#fff', .7]] : [[0, '#fff', 1], [.34, '#fff', 1], [.5, '#fff', .6], [.7, '#fff', .9], [1, '#fff', 1]]);
  defs.push(`<linearGradient id="mark" x1="0" y1="0" x2="0" y2="1">${(dark ? ['#fff', '#eff0f2', '#a4a8b0'] : ['#5b5d6b', '#363742', '#14141a']).map((color, i) => `<stop offset="${i/2}" stop-color="${color}"/>`).join('')}</linearGradient>`);
  blur('soft', rim*.8); blur('softer', rim*2.2); blur('under', 13); blur('contact', edge*2.6); blur('near', edge*.8);
  /* the mark is thick: its upper left edges take the light, the lower right ones lose it */
  const side = (name, x, y, by, color, alpha) => `<feOffset in="SourceAlpha" dx="${n1(x)}" dy="${n1(y)}"/><feGaussianBlur stdDeviation="${n1(by)}"/><feComposite in="SourceAlpha" operator="out" result="${name}"/><feFlood flood-color="${color}" flood-opacity="${alpha}"/><feComposite in2="${name}" operator="in" result="${name}"/>`;
  defs.push(`<filter id="thick" filterUnits="userSpaceOnUse" x="0" y="0" width="1024" height="1024" color-interpolation-filters="sRGB">`
    +side('shade', -edge*.8, -edge*1.3, edge*.8, dark ? '#3c414b' : '#000', dark ? .75 : .8)+side('shine', edge*.7, edge, edge*.45, dark ? '#fff' : '#b9bccd', dark ? 1 : .85)
    +`<feMerge><feMergeNode in="SourceGraphic"/><feMergeNode in="shade"/><feMergeNode in="shine"/></feMerge></filter>`);
  defs.push(`<mask id="tile" maskUnits="userSpaceOnUse" x="0" y="0" width="1024" height="1024"><path d="${tile}" fill="#fff"/></mask><path id="tree" transform="translate(${n1(512-tree/2)} ${n1(512-552*scale)}) scale(${scale.toFixed(4)})" fill-rule="evenodd" d="${bold ? mark.split(/(?=M)/)[0] : mark}"/>`
    +`<mask id="lens" maskUnits="userSpaceOnUse" x="0" y="0" width="1024" height="1024"><path d="${tile}" fill="none" stroke="#fff" stroke-width="${rim*3}" filter="${id('near')}"/></mask>`);
  const ink = dark ? '#000' : '#2b3350', stroke = (width, more) => `<path d="${tile}" fill="none" stroke="${id('glint')}" stroke-width="${width}" ${more}/>`;
  /* the lines are cut into the ground: each has a shadow on one side */
  const cuts = `<g fill="none" stroke-width="${wide}" opacity="${line}"><g transform="translate(0 ${n1(wide*.8)})" style="filter:brightness(${dark ? 0 : 4})" opacity=".6">${lines}</g>${lines}</g>`;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${pixels}" height="${pixels}" viewBox="${n1(512-view/2)} ${n1(512-view/2)} ${n1(view)} ${n1(view)}"><defs>${defs.join('')}</defs>`
    +`<path d="${tile}" transform="translate(0 9)" fill-opacity=".34" filter="${id('under')}"/>`
    +`<g mask="${id('tile')}"><g id="floor">${body}</g>`
    /* near its edge the glass bends the colours under it; the lines stay whole */
    +`<g mask="${id('lens')}"><use href="#floor" transform="translate(512 512) scale(1.07) translate(-512 -512)"/></g>${cuts}`
    +`<rect width="1024" height="1024" fill="${id('light')}"/>`
    +`${stroke(rim*3, `opacity="${dark ? .2 : .5}" filter="${id('softer')}"`)}${stroke(rim*2, `opacity="${dark ? .42 : .7}" filter="${id('soft')}"`)}${stroke(rim, `opacity="${dark ? .8 : 1}"`)}</g>`
    +`<use href="#tree" fill="${ink}" opacity="${dark ? .6 : .3}" transform="translate(0 ${n1(edge*2.4)})" filter="${id('contact')}"/><use href="#tree" fill="${ink}" opacity="${dark ? .5 : .3}" transform="translate(0 ${n1(edge*.7)})" filter="${id('near')}"/>`
    +`<g filter="${id('thick')}"><use href="#tree" fill="${id('mark')}"${bold ? ` stroke="${id('mark')}" stroke-width="${n1(bold/scale)}" stroke-linejoin="round"` : ''}/></g></svg>`;
}

/* The smaller the icon, the fewer the lines and the wider the light on the edges; at 16 pixels only the colour is left. */
const LARGE = {every:2, wide:3, line:.42, tree:560, rim:9, edge:6}, SIZES = {
  1024:LARGE, 512:LARGE, 256:{...LARGE, every:3, wide:5, rim:10, edge:7}, 128:{every:4, wide:8, line:.36, tree:590, rim:12, edge:9},
  64:{every:6, wide:15, line:.3, tree:610, rim:19, edge:13}, 32:{every:0, tree:650, rim:30, edge:16}, 16:{every:0, tree:620, rim:22, edge:8, bold:14, view:TILE.size*16/14},
};
const browser = process.env.CHROMIUM, work = mkdtempSync(join(tmpdir(), 'icon-'));
if (!browser) throw new Error('Set CHROMIUM to the program of a headless Chromium.');
mkdirSync(join(HERE, 'icon'), {recursive:true});
for (const theme of ['light', 'dark']) for (const [pixels, how] of Object.entries(SIZES)) {
  const page = join(work, 'icon.html'); writeFileSync(page, `<!doctype html><style>body{margin:0}svg{display:block}</style>${icon(theme === 'dark', pixels, how)}`);
  execFileSync(browser, ['--headless', '--hide-scrollbars', '--force-color-profile=srgb', '--default-background-color=00000000', `--user-data-dir=${join(work, 'profile')}`, `--window-size=${pixels},${pixels}`, `--screenshot=${join(HERE, 'icon', `${theme}-${pixels}.png`)}`, `file://${page}`], {stdio:'ignore'});
}
rmSync(work, {recursive:true});
