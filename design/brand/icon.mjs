/* Draws the app icon: node design/brand/icon.mjs
   Writes icon/<light|dark>[-128|-32|-16].svg here; scripts/bundle-macos.sh turns them into the icon files.
   The lines are the light behind the cards and the map (AIR_F in ui/home.js), traced as curves: its two fields, its colours
   and its strengths. The numbers are read from that file, and the script stops if its formulas are no longer these. */
import {mkdirSync, readFileSync, writeFileSync} from 'node:fs';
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
const TILE = {at:100, size:824, corner:185}, half = TILE.size/2, C = Math.cos(TILT), S = Math.sin(TILT);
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

/* every: one line of the field in how many; wide: their width; bold: how much stronger than in the app; tree: width of the mark */
function icon(dark, {every, wide, bold, tree}) {
  const T = scene.time, ground = rgb(base(dark ? 'dark' : 'light')), defs = []; let body = '';
  /* along one line the field stays the same, so its colour only changes with x (or y) */
  const paint = (color, upright) => {
    const id = `g${defs.length}`, [x1, y1] = px([-1, -1]), [x2, y2] = px([1, 1]);
    const stops = [0, 1, 2, 3, 4].map(i => `<stop offset="${i/4}" stop-color="${hex(color(i/2-1))}"/>`).join('');
    defs.push(`<linearGradient id="${id}" gradientUnits="userSpaceOnUse" x1="${x1}" y1="${y1}" x2="${upright ? x1 : x2}" y2="${upright ? y2 : y1}">${stops}</linearGradient>`); return `url(#${id})`;
  };
  const tint = a => paint(x => film(a*.34+x*.1+T*.012).map((k, n) => dark ? ground[n]+k*k*.47 : ground[n]+((1+k)/2-ground[n])*.58));
  body += `<rect x="${TILE.at}" y="${TILE.at}" width="${TILE.size}" height="${TILE.size}" fill="${tint(Math.min(...A.flat()))}"/>`;
  for (const a of levels(A, 1/18)) body += `<path fill="${tint(a+1/36)}" d="${area(A, a)}"/>`;
  /* the ground shows most where the field rises; elsewhere the tile's own colour covers it, in thin layers */
  const show = f => dark ? (.05+.42*f*f)/.47 : (.08+.5*f*f)/.58, low = F.map(r => r.map(f => -show(f))), steps = 16; let left = 1;
  for (let i = 0; i < steps; i++) { const now = 1-(i+.5)/steps; body += `<path fill="${hex(ground)}" fill-opacity="${(1-now/left).toFixed(3)}" d="${area(low, -(1-i/steps))}"/>`; left = now; }

  for (const [G, width, color, strength, upright] of [
    [B, .7, (v, y) => film(v*.34+.22-y*.1+T*.012).map(k => dark ? k : k*.8), f => dark ? .1+.3*(1-f) : .12+.3*(1-f), true],
    [A, .9, (v, x) => film(v*.34+x*.1+T*.012).map(k => dark ? k : k*.72), f => dark ? .16+.8*f : .2+.65*f, false],
  ]) if (every) for (const v of levels(G, every/18)) {
    const stroke = paint(t => color(v, t), upright); let d = '';
    for (const whole of trace(G, v)) {
      const line = thin(whole, .25), power = line.map(p => Math.round(Math.min(1, strength(fold(...p))*bold)*12));
      for (let i = 0; i+1 < line.length;) { let j = i+1; while (j+1 < line.length && power[j] === power[i]) j++;
        if (power[i]) d += `<path stroke-opacity="${(power[i]/12).toFixed(2)}" d="${curve(line.slice(i, j+1), line[i-1], line[j+1])}"/>`; i = j; }
    }
    body += `<g stroke="${stroke}" stroke-width="${n1(width*wide)}">${d}</g>`;
  }
  const scale = tree/1241, rect = `x="${TILE.at}" y="${TILE.at}" width="${TILE.size}" height="${TILE.size}" rx="${TILE.corner}"`;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024"><defs><clipPath id="tile"><rect ${rect}/></clipPath>${defs.join('')}</defs>`
    +`<g clip-path="url(#tile)" fill="none">${body}</g><rect ${rect} fill="none" stroke="${dark ? '#3a3d40' : '#d9d9d9'}" stroke-width="2"/>`
    +`<path transform="translate(${n1(512-tree/2)} ${n1(512-552*scale)}) scale(${scale.toFixed(4)})" fill="${dark ? '#fff' : '#111'}" fill-rule="evenodd" d="${mark}"/></svg>\n`;
}

/* The smaller the icon, the fewer and stronger the lines; at 16 pixels only the colour is left. */
const SIZES = {'':{every:1, wide:2.4, bold:1, tree:560}, '-128':{every:3, wide:6, bold:1, tree:580}, '-32':{every:8, wide:20, bold:.8, tree:640}, '-16':{every:0, tree:680}};
mkdirSync(join(HERE, 'icon'), {recursive:true});
for (const theme of ['light', 'dark']) for (const [size, how] of Object.entries(SIZES)) writeFileSync(join(HERE, 'icon', `${theme}${size}.svg`), icon(theme === 'dark', how));
