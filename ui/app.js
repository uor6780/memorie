(() => {
'use strict';
const $ = s => document.querySelector(s), esc = s => String(s).replace(/[&<>"]/g, c => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;'}[c]));
const clamp = (v,a,b) => Math.max(a, Math.min(b, v)), f1 = v => +v.toFixed(1), PI = Math.PI;
const WHO = {Y:'You', C:'Claude Code', X:'Codex'}, byName = id => ({you:'You', memorie:'Memorie'})[id] || (window.MEMORIE_AGENTS || []).find(a => a.id === id)?.name || id || '';
const plain = s => String(s || '').normalize('NFD').replace(/\p{M}/gu,'').toLowerCase(); // Searches ignore capitals and accents.
const ago = m => { if (m < 1) return 'just now'; const [n,u] = m < 59.5 ? [Math.round(m),'minute'] : m < 1410 ? [Math.round(m/60),'hour'] : [Math.round(m/1440),'day']; return n === 1 && u === 'day' ? 'yesterday' : `${n} ${u}${n === 1 ? '' : 's'} ago`; };
const ctx = document.createElement('canvas').getContext('2d'), widths = new Map();
const tw = (s,size) => { let w = widths.get(s); if (w === undefined) { ctx.font = '600 20px -apple-system,system-ui,sans-serif'; widths.set(s, w = ctx.measureText(s).width/20); } return w*size; };
const seeded = s => { let h = 2166136261; for (const c of s) h = Math.imul(h^c.charCodeAt(0), 16777619); return () => ((h = Math.imul(h^h>>>15, 2246822507)+0x6D2B79F5|0)>>>0)/4294967296; };
const FORMAT = window.MemorieFormat, LIMITS = [150,24], short = (s, most = 34) => s.length > most ? s.slice(0,Math.ceil(most*.6))+'\u2026'+s.slice(-Math.floor(most*.35)) : s;
const send = m => window.ipc?.postMessage(JSON.stringify(m));

/* ---------- Data ---------- */
/* The type of a map that is seen from far away: shorter names in larger letters, so they can be read before zooming in. */
const BIG = {file:15, folder:19, core:30, note:15.5, words:46}, NEAR = {folder:13, core:21, note:11.5, words:76};
function parse(src) {
  const {files:all, notes} = FORMAT.read(src.raw), {files:kept, hidden} = FORMAT.pick(all, ...LIMITS);
  const nodes = [], by = new Map(), add = n => { n.kids = []; n.ends = []; n.refs ||= []; n.tag = short(n.name); nodes.push(n); by.set(n.id, n); return n; };
  const root = add({id:'/', kind:'core', name:src.name || 'Untitled'}), folder = p => { if (!p) return root; if (by.has(p)) return by.get(p); const c = p.lastIndexOf('/'), parent = folder(p.slice(0, Math.max(0,c))), n = add({id:p, kind:'folder', name:p.slice(c+1), parent}); parent.kids.push(n); return n; };
  const files = kept.map(f => { const parent = folder(f.dir), n = add({...f, id:f.path, kind:'file', parent}); parent.kids.push(n); return n; }), find = FORMAT.finder(files);
  for (const [d,names] of hidden) folder(d).more = names;
  const loose = notes.sort((a,b) => b.w-a.w).slice(0, 120).map(n => { let id = '#'+n.name.slice(0,60).toLowerCase().replace(/[^a-z0-9]+/g,'-'); while (by.has(id)) id += '-'; return add({...n, id}); });
  for (const n of nodes) for (const r of new Set(n.refs.map(r => find(r, n.dir)))) if (r && r !== n) { const e = {a:n, b:r}; n.ends.push({o:r,e}); if (n.kind !== 'file') r.ends.push({o:n,e}); }
  const spot = s => by.get(String(s || '').replace(/^(file|folder):/,'').replace(/\/+$/,'')), wide = [];
  for (const p of src.purposes || []) { const n = p.subject === 'project' ? root : spot(p.subject); if (n && p.purpose) n.about = p; }
  const tie = (a,b,quiet) => { if (!a || !b || a === b || a === root || b === root) return null; const e = a.ends.find(x => x.o === b)?.e || b.ends.find(x => x.o === a)?.e || wide.find(e => e.a === a && e.b === b || e.a === b && e.b === a); if (e) return e; const made = {a, b, quiet}; if (a.kind === 'file' && b.kind === 'file') a.ends.push({o:b, e:made}); else wide.push(made); return made; };
  for (const r of src.relations || []) { const e = tie(spot(r.from), spot(r.to)); if (e && !e.why) Object.assign(e, {why:r.why, by:r.author, quiet:false}); }
  const flows = (src.flows || []).map(f => ({...f, steps:(f.steps || []).map(s => ({...s, n:spot(s.path)}))})); for (const f of flows) { const L = f.steps.map(s => s.n).filter(Boolean); L.forEach((n,i) => i && tie(L[i-1], n, true)); }
  for (const n of loose) { n.parent = n.ends.map(e => e.o).sort((a,b) => b.w-a.w)[0]?.parent || root; n.parent.kids.push(n); }
  const top = Math.max(1, ...files.map(n => n.w)), topL = Math.max(1, ...loose.map(n => n.w));
  const small = files.length <= 32, mid = files.length <= 40; for (const n of files) { n.s = small ? 1.06+.28*Math.pow(n.w/top,.7) : mid ? 1+.36*Math.pow(n.w/top,.7) : .9+.46*Math.pow(n.w/top,.7); n.ls = small ? 11.6 : mid ? 10.5 : BIG.file; if (!mid) n.tag = short(n.name, 16); n.nw = tw(n.tag,n.ls)/2; n.hw = 20*n.s; n.hh = 26*n.s; }
  for (const n of loose) { n.s = .8+.5*Math.sqrt(n.w/topL); n.hw = n.hh = 8.5*n.s; }
  return {...src, flows, wide, place:src.root, name:root.name, nodes, by, root, bare:!all.length, type:mid ? NEAR : BIG, errors:src.failing ? src.failing.length : all.reduce((s,n) => s+n.err, 0), when:all.length ? Math.min(...all.map(n => n.when)) : 0, mark:FORMAT.mark(src), shut:new Set()};
}

/* ---------- Layout ----------
   1 Every folder is a node with its files on a ring around it. 2 The rings are arranged so that linked folders
   are neighbours and branches stay clear. 3 Files take the place on their ring that faces what they link to.
   4 Every link picks the bend that avoids pages and other links. 5 Comments take the nearest free spot. */
const SPOTS = [.2,.35,.5,.65,.8], NOTES = 8, MAX = .88; // A page is never drawn larger than this at rest, however small the project.
const seg = (p,q,r) => (q[0]-p[0])*(r[1]-p[1])-(q[1]-p[1])*(r[0]-p[0]);
const cross = (a,b,c,d) => seg(a,b,c)*seg(a,b,d) < 0 && seg(c,d,a)*seg(c,d,b) < 0;
const inBox = (x,y,n,m) => Math.abs(x-n.x) < (n.foot && y > n.y+n.hh-1 ? Math.max(n.hw,n.nw) : n.hw)+m && y > n.y-n.hh-m && y < n.y+n.hh+(n.foot||0)+m;
const bez = (p,c,d,q,n) => Array.from({length:n+1}, (_,i) => { const t = i/n, u = 1-t; return [u*u*u*p[0]+3*u*u*t*c[0]+3*u*t*t*d[0]+t*t*t*q[0], u*u*u*p[1]+3*u*u*t*c[1]+3*u*t*t*d[1]+t*t*t*q[1]]; });
function branch(a, b) { const dx = b.x-a.x, dy = b.y-a.y, h = Math.abs(dx) > Math.abs(dy)*.8, u = h ? .5 : .16, v = h ? .16 : .5;
  const c = [a.x+dx*u, a.y+dy*v], d = [b.x-dx*u, b.y-dy*v]; return {a, b, c, d, pts:bez([a.x,a.y],c,d,[b.x,b.y],24)}; }
/* Finding the arrangement takes seconds on a real project, so what it finds is kept by its exact input, here and on
   disk, and it is looked for in short turns (see prepare) that never hold the page. */
const PLACES = new Map(); try { localStorage.removeItem('memorie-way'); for (const [k,v] of JSON.parse(localStorage.getItem('memorie-places')) || []) PLACES.set(k,v); } catch {}
const keepPlaces = (k,v) => { PLACES.delete(k); PLACES.set(k,v); while (PLACES.size > 80) PLACES.delete(PLACES.keys().next().value); try { localStorage.setItem('memorie-places', JSON.stringify([...PLACES])); } catch {} };
const digest = s => { let a = 2166136261, b = 5381; for (let i = 0; i < s.length; i++) { const c = s.charCodeAt(i); a = Math.imul(a^c, 16777619); b = Math.imul(b, 33)^c; } return (a>>>0).toString(36)+(b>>>0).toString(36)+s.length.toString(36); };
function grow(P) { const g = growing(P); while (!g.next().done); return P; }
const turns = new MessageChannel(), due = []; turns.port1.onmessage = () => due.shift()?.(); const breath = () => new Promise(r => { due.push(r); turns.port2.postMessage(0); }); // Timers would add a wait to every turn.
function prepare(P, turn = 12) { // Arranges a project that is not on screen, in short turns. Asking again joins the work under way.
  if (P.area) return Promise.resolve(); if (P.job) { P.job.turn = Math.max(P.job.turn, turn); return P.job.done; }
  const job = P.job = {turn, off:false}, g = growing(P); return job.done = (async () => { try { while (!job.off) { const t = performance.now(); while (performance.now()-t < job.turn) if (g.next().done) { P.fixed = null; return; } await breath(); } } finally { if (P.job === job) P.job = null; } })(); }
const stop = P => { if (P?.job) { P.job.off = true; P.job = null; } };
// Only what the frame of a curve touches can be under it.
const close = (L,p,c,d,q,m) => { const x0 = Math.min(p[0],c[0],d[0],q[0])-m, x1 = Math.max(p[0],c[0],d[0],q[0])+m, y0 = Math.min(p[1],c[1],d[1],q[1])-m, y1 = Math.max(p[1],c[1],d[1],q[1])+m; return L.filter(n => { const w = Math.max(n.hw, n.nw||0); return n.x+w > x0 && n.x-w < x1 && n.y+n.hh+(n.foot||0) > y0 && n.y-n.hh < y1; }); };
const frame = z => { const b = [1e9,1e9,-1e9,-1e9]; for (const [x,y] of z) { if (x < b[0]) b[0] = x; if (y < b[1]) b[1] = y; if (x > b[2]) b[2] = x; if (y > b[3]) b[3] = y; } return b; }, apart = (a,b) => a[0] > b[2] || b[0] > a[2] || a[1] > b[3] || b[1] > a[3];
function* growing(P) {
  const rnd = seeded(P.name+'b'), open = n => { for (let p = n.parent; p; p = p.parent) if (P.shut.has(p)) return false; return true; };
  for (const n of P.nodes) { n.x = undefined; n.foot = 0; n.label = false; n.marks = []; n.type = n.kind === 'file' ? n.ls : P.type[n.kind] || P.type.note; }
  const hubs = P.nodes.filter(n => (n.kind === 'folder' || n.kind === 'core') && open(n));
  for (const f of hubs) { f.text = f.tag; const core = f.kind === 'core', w = tw(f.text, core ? P.type.core : P.type.folder); f.hw = core ? w/2+20 : Math.max(20, w/2+3); f.hh = core ? P.type.core*.55+12.5 : 25+(P.type.folder-13)*.9;
    f.files = P.shut.has(f) ? [] : f.kids.filter(k => k.kind === 'file'); f.sub = P.shut.has(f) ? [] : f.kids.filter(k => k.kind === 'folder'); if (P.shut.has(f)) f.text += `  ${count(f)}`; }
  const files = hubs.flatMap(f => f.files), air = files.length <= 40 ? 17 : 7;
  for (const n of files) { n.label = true; n.foot = 14*Math.max(1, n.ls/10.8); } // A page without its name says nothing.
  const box = n => ({w:Math.max(n.hw, n.label ? n.nw : 0), t:n.hh, b:n.hh+n.foot});
  // Ring of a folder: free arcs between its branches, files spread over them.
  const slots = (f, r, gaps) => { const n = f.files.length, sq = f.kind === 'core' ? [r+34,r*.86] : [r*1.04,r], out = []; if (!n) return out;
    const free = [], G = gaps.slice().sort((a,b) => a-b), pad = f.kind === 'core' ? .3 : clamp(26/r,.2,.5);
    if (!G.length) free.push([0,2*PI]); else G.forEach((g,i) => { const z = i+1 < G.length ? G[i+1] : G[0]+2*PI; if (z-g > pad*2+.05) free.push([g+pad, z-pad]); });
    const step = Math.min(free.reduce((s,a) => s+a[1]-a[0], 0)/n, n < 5 ? Math.max(air > 7 ? 104 : 78, 2*Math.max(...f.files.map(k => box(k).w))+air+4)/r : 9); // Wide names need their room on the ring, or it grows without end.
    const far = f.up ?? 0; // Few files gather on the far side of the folder.
    let left = n; const arcs = free.map(a => ({a, len:a[1]-a[0], n:0})); while (left--) { arcs.sort((p,q) => q.len/(q.n+1)-p.len/(p.n+1)); arcs[0].n++; }
    for (const {a,len,n:k} of arcs) { const s = Math.min(step*1.15, len/k), m = (a[0]+a[1])/2; for (let i = 0; i < k; i++) { const t = m+(i-(k-1)/2)*s; out.push([Math.cos(t)*sq[0], Math.sin(t)*sq[1], t]); } }
    return out; };
  const fixed = P.fixed; const place = f => { for (let r = f.kind === 'core' ? (air > 7 ? 104 : 84) : 58; ; r += 3) { const s = slots(f, r, f.gaps || []); f.r = r; f.slots = s; if (r > 520) return;
      const b = {w:Math.max(...f.files.map(n => box(n).w), 0), t:Math.max(...f.files.map(n => n.hh), 0)}; let bad = false; const L = f.files.map((n,i) => ({x:s[i][0], y:s[i][1], ...box(n)}));
      for (let i = 0; i < L.length && !bad; i++) { const p = L[i]; if (Math.abs(p.x) < p.w+f.hw+14 && p.y+p.b+air > -f.hh && p.y-p.t-air < f.hh) bad = true; for (let j = 0; j < i; j++) { const q = L[j]; if (Math.abs(p.x-q.x) < p.w+q.w+air && p.y+p.b+air > q.y-q.t && q.y+q.b+air > p.y-p.t) { bad = true; break; } } }
      if (!bad) return; } };
  hubs.forEach(f => { f.x = f.y = 0; { const k = f.sub.length+(f.parent ? 1 : 0); f.gaps = f.files.length ? Array.from({length:Math.max(1,k)}, (_,i) => i*2*PI/Math.max(1,k)) : []; } /* as many gaps as branches, so the ring keeps this size */ f.files.sort((a,b) => b.w-a.w); f.files = f.files.filter((_,i) => i%2).reverse().concat(f.files.filter((_,i) => !(i%2))); place(f); const m = Math.max(...f.files.map(n => n.hh), 0); f.X = f.files.length ? f.r+Math.max(30, ...f.files.map(n => box(n).w))+(f.kind === 'core' ? 34 : 0) : f.hw+8; f.Y = f.files.length ? f.r+m*.9 : f.hh+8; if (f.files.length < 4 && f.kind !== 'core' && f.files.length) { f.X *= .86; f.Y *= .86; } });
  const area = hubs.reduce((s,f) => s+4*f.X*f.Y, 0), W = Math.max(760, Math.sqrt(area*1.5*1208/880), fixed ? fixed.area[0] : 0), H = W*880/1208;
  const home = f => { while (f && !hubs.includes(f)) f = f.parent; return f; }, tie = new Map();
  const seen = new Set(), links = [], extra = [], per = new Map(); for (const n of files) for (const {o,e} of n.ends) if (o.kind === 'file' && files.includes(o)) { const k = [n.id,o.id].sort().join('>'); if (seen.has(k)) continue; seen.add(k); extra.push({e, a:e.a, b:e.b, w:Math.sqrt(e.a.w*e.b.w)}); }
  // At rest: every link inside a folder and the strongest ones between folders. The others appear with their file.
  let far = 0; for (const l of extra.splice(0).sort((a,b) => b.w-a.w)) { const c = l.a.parent !== l.b.parent; if (l.e.quiet) { l.more = true; extra.push(l); continue; } const u = per.get(l.a)||0, v = per.get(l.b)||0; if (c && (far >= 17 || u > 2 || v > 2)) { l.more = true; extra.push(l); continue; } if (c) { far++; per.set(l.a,u+1); per.set(l.b,v+1); } links.push(l); }
  for (const {a,b} of links) if (a.parent !== b.parent) { const p = hubs.indexOf(a.parent), q = hubs.indexOf(b.parent), i = Math.min(p,q), j = Math.max(p,q); tie.set(i*99+j, (tie.get(i*99+j)||0)+1); }
  const ties = [...tie].map(([k,v]) => [Math.floor(k/99), k%99, v]), par = hubs.map(f => hubs.indexOf(f.parent)), N = hubs.length;
  /* What an arrangement costs. Moving one folder changes few of its terms, so each is kept and only those are worked
     out again. They are always added in the same order, so the result is the same to the last bit. */
  const X = hubs.map(f => f.X), Y = hubs.map(f => f.Y), wall = new Float64Array(N), over = new Float64Array(N*N), up = new Float64Array(N), way = new Float64Array(N*N*6), ways = new Uint8Array(N*N), pull = new Float64Array(ties.length), near = files.length > 60 ? 2.4 : 9, below = hubs.map((_,i) => par.flatMap((p,j) => p === i ? [j] : [])), tied = hubs.map((_,i) => ties.flatMap(([a,b],k) => a === i || b === i ? [k] : []));
  const walls0 = (o,i) => { const [x,y] = o[i]; wall[i] = 9*(Math.max(0,X[i]-x)+Math.max(0,x+X[i]-W)+Math.max(0,Y[i]-y)+Math.max(0,y+Y[i]-H)); const p = par[i]; up[i] = p < 0 ? near*Math.hypot(x-W/2,y-H/2) : .55*Math.hypot(x-o[p][0], y-o[p][1]); };
  const pair = (o,i,j) => { const a = o[i], b = o[j], ox = X[i]+X[j]+16-Math.abs(a[0]-b[0]), oy = Y[i]+Y[j]+14-Math.abs(a[1]-b[1]); over[i*N+j] = ox > 0 && oy > 0 ? 14*Math.min(ox,oy)+50 : 0; };
  const pass = (o,i,j) => { const p = par[i]; if (p < 0 || j === i || j === p) return; const at = i*N+j, P0 = o[p], x = o[i][0], y = o[i][1], q = o[j]; let n = 0; if (Math.min(P0[0],x)-q[0] < X[j] && q[0]-Math.max(P0[0],x) < X[j] && Math.min(P0[1],y)-q[1] < Y[j] && q[1]-Math.max(P0[1],y) < Y[j]) for (let k = 0; k < 5; k++) { const t = SPOTS[k], dx = (P0[0]+(x-P0[0])*t-q[0])/X[j], dy = (P0[1]+(y-P0[1])*t-q[1])/Y[j], e = dx*dx+dy*dy; if (e < 1) way[at*6+n++] = 90*(1-e)+30; } if (j < i && par[j] >= 0 && cross(P0,o[i],o[par[j]],q)) way[at*6+n++] = 260; ways[at] = n; };
  const tug = (o,k) => { const [i,j,v] = ties[k]; pull[k] = .34*v**.8*Math.hypot(o[i][0]-o[j][0], o[i][1]-o[j][1]); };
  const span = o => { let x0 = 1e9, y0 = 1e9, x1 = -1e9, y1 = -1e9; for (let i = 0; i < N; i++) { x0 = Math.min(x0,o[i][0]-X[i]); x1 = Math.max(x1,o[i][0]+X[i]); y0 = Math.min(y0,o[i][1]-Y[i]); y1 = Math.max(y1,o[i][1]+Y[i]); } return 2.2*Math.max(x1-x0, (y1-y0)*1.38); }; // The smaller the whole, the larger it is seen.
  const sum = o => { let s = span(o); for (let i = 0; i < N; i++) { s += wall[i]; for (let j = 0, at = i*N; j < i; j++, at++) if (over[at]) s += over[at]; s += up[i]; if (par[i] >= 0) for (let j = 0, at = i*N; j < N; j++, at++) for (let k = 0, n = ways[at]; k < n; k++) s += way[at*6+k]; } for (let k = 0; k < pull.length; k++) s += pull[k]; return s; };
  const moved = (o,m) => { walls0(o,m); for (const c of below[m]) walls0(o,c); for (let j = 0; j < m; j++) pair(o,m,j); for (let i = m+1; i < N; i++) pair(o,i,m); for (let j = 0; j < N; j++) { pass(o,m,j); pass(o,j,m); for (const c of below[m]) { pass(o,c,j); pass(o,j,c); } } for (const k of tied[m]) tug(o,k); };
  const cost = o => { ways.fill(0); for (let i = 0; i < N; i++) { walls0(o,i); for (let j = 0; j < i; j++) pair(o,i,j); for (let j = 0; j < N; j++) pass(o,i,j); } for (let k = 0; k < ties.length; k++) tug(o,k); return sum(o); };
  const first = hubs.map(f => f.files.slice()), key = fixed ? '' : digest(JSON.stringify([P.name, W, H, hubs.map(f => [f.id,f.X,f.Y,f.r,par[hubs.indexOf(f)]]), files.map(n => [n.id,n.hw,n.hh,n.nw,n.foot]), first.map(L => L.map(n => n.id)), links.map(l => [l.a.id,l.b.id,l.w])])), known = key && PLACES.get(key);
  let best = known ? [0, known[0]] : null; for (let run = 0; !known && run < (fixed ? 1 : 3); run++) { let o = hubs.map((f,i) => i ? [f.X+rnd()*(W-2*f.X), f.Y+rnd()*(H-2*f.Y)] : [W/2,H/2]), c = cost(o), T = 260; const steps = fixed ? 1 : N > 6 ? 11000 : 5000, dk = Math.pow(.6/T, 1/steps);
    for (let it = 0; it < steps; it++, T *= dk) { if (it%16 === 15) yield; const i = Math.floor(rnd()*N), a = o[i], j = rnd() < .16 ? Math.floor(rnd()*N) : -1, b = j >= 0 ? o[j] : null, z = 14+T*1.3; if (b) { o[i] = b; o[j] = a; } else o[i] = [a[0]+(rnd()-.5)*z*2, a[1]+(rnd()-.5)*z*2]; moved(o,i); if (b) moved(o,j); const d = sum(o); if (d < c || rnd() < Math.exp((c-d)/T)) c = d; else { o[i] = a; if (b) o[j] = b; moved(o,i); if (b) moved(o,j); } }
    if (!best || c < best[0]) best = [c, o.map(p => p.slice())]; }
  hubs.forEach((f,i) => { [f.x,f.y] = best[1][i]; });
  if (fixed) for (const f of hubs) { const p = fixed.at.get(f.id), a = rnd()*2*PI; [f.x,f.y] = p || [f.parent.x+Math.cos(a)*(f.parent.X+f.X)*.8, f.parent.y+Math.sin(a)*(f.parent.Y+f.Y)*.8]; }
  P.tree = hubs.filter(f => f.parent).map(f => branch(f.parent, f));
  for (const f of hubs) { f.gaps = P.tree.filter(b => b.a === f || b.b === f).map(b => { const z = b.a === f ? b.pts : b.pts.slice().reverse(), p = z.find(p => Math.hypot(p[0]-f.x,p[1]-f.y) > f.r) || z[z.length-1]; return Math.atan2(p[1]-f.y, p[0]-f.x); }); place(f); }
  // Files take the place on the ring that keeps their links short and uncrossed.
  const put = f => f.files.forEach((n,i) => { n.x = f.x+f.slots[i][0]; n.y = f.y+f.slots[i][1]-n.foot*.4; }); hubs.forEach(put);
  const of = new Map(files.map(n => [n, links.filter(l => l.a === n || l.b === n)])), hubsWith = hubs.filter(f => f.files.length > 1), pt = n => [n.x,n.y];
  const local = L => { let s = 0; for (const l of L) { const a = pt(l.a), b = pt(l.b); s += Math.hypot(a[0]-b[0],a[1]-b[1])*(.5+Math.min(1,l.w/30)*.5); for (const m of links) if (m !== l && m.a !== l.a && m.b !== l.b && m.a !== l.b && m.b !== l.a && cross(a,b,pt(m.a),pt(m.b))) s += 42; for (const f of hubs) for (const t of [.25,.5,.75]) if (inBox(a[0]+(b[0]-a[0])*t, a[1]+(b[1]-a[1])*t, f, 4)) s += 34; const g = l.a.parent; if (g.files) for (const n of files) if (n !== l.a && n !== l.b && (n.parent === g || n.parent === l.b.parent)) for (const t of [.3,.5,.7]) if (inBox(a[0]+(b[0]-a[0])*t, a[1]+(b[1]-a[1])*t, n, 2)) s += 26; } return s; };
  if (known) hubs.forEach((f,i) => { f.files = known[1][i].map(j => first[i][j]); put(f); });
  else if (links.length && !fixed && hubsWith.length) { let T = 90; const steps = 5200, dk = Math.pow(1/T, 1/steps); for (let it = 0; it < steps; it++, T *= dk) { if (it%8 === 7) yield; const f = hubsWith[Math.floor(rnd()*hubsWith.length)], i = Math.floor(rnd()*f.files.length), j = Math.floor(rnd()*f.files.length); if (i === j) continue; const p = f.files[i], q = f.files[j], L = [...new Set([...of.get(p),...of.get(q)])]; if (!L.length) continue; const c = local(L), sw = () => { [f.files[i],f.files[j]] = [f.files[j],f.files[i]]; put(f); }; sw(); const d = local(L); if (d > c && rnd() > Math.exp((c-d)/T)) sw(); } }
  if (key && !known) keepPlaces(key, [best[1], hubs.map((f,i) => f.files.map(n => first[i].indexOf(n)))]);
  if (fixed) for (const n of files) { const p = fixed.at.get(n.id); if (p) [n.x,n.y] = p; }
  // Single pages move the last few pixels that are missing.
  const all = [...files, ...hubs], half = n => n.kind === 'file' ? box(n).w : n.hw;
  for (let it = 0; it < 220; it++) { yield; let any = false; for (let i = 0; i < files.length; i++) { const p = files[i]; for (let j = i+1; j < all.length; j++) { const q = all[j], dx = q.x-p.x, ph = (p.hh*2+p.foot)/2, qh = (q.hh*2+(q.foot||0))/2, dy = (q.y+(q.foot||0)/2)-(p.y+p.foot/2), ox = half(p)+half(q)+(q.kind === 'core' ? 46 : q.kind === 'folder' ? 15 : air+1)-Math.abs(dx), oy = ph+qh+(q.kind === 'core' ? 44 : air+1)-Math.abs(dy); if (ox <= .1 || oy <= .1) continue; any = true; const u = q.kind === 'file' ? .3 : 0, m = q.kind === 'file' ? .3 : .6; if (ox < oy) { const s = dx < 0 ? -ox : ox; p.x -= s*m; q.x += s*u; } else { const s = dy < 0 ? -oy : oy; p.y -= s*m; q.y += s*u; } }
      for (const b of P.tree) for (let k = 3; k < 22; k++) { const [x,y] = b.pts[k]; const w = half(p)+7; if (Math.abs(x-p.x) < w && y > p.y-p.hh-7 && y < p.y+p.hh+p.foot+7) { any = true; const z = b.pts[k-1], q = b.pts[k+1], g = Math.hypot(q[0]-z[0],q[1]-z[1])||1, nx = -(q[1]-z[1])/g, ny = (q[0]-z[0])/g, s = (p.x-x)*nx+(p.y+p.foot/2-y)*ny < 0 ? -1 : 1; p.x += nx*s*1.6; p.y += ny*s*1.6; break; } } } if (!any) break; }
  // Links.
  const rim = (n, c, g = 3.5) => { const dx = c[0]-n.x, dy = c[1]-n.y, hh = n.hh+g, kx = (n.hw+g)/Math.abs(dx||1e-6); let k = Math.min(kx, hh/Math.abs(dy||1e-6)); if (n.foot && dy*k > n.hh-2) k = Math.min((Math.max(n.hw,n.nw)+g)/Math.abs(dx||1e-6), (hh+n.foot)/Math.abs(dy)); return [n.x+dx*k, n.y+dy*k]; }, badge = (n,p) => n.err && Math.hypot(p[0]-n.x+n.hw-1,p[1]-n.y+n.hh-2) < 13;
  links.sort((a,b) => Math.hypot(a.a.x-a.b.x,a.a.y-a.b.y)-Math.hypot(b.a.x-b.b.x,b.a.y-b.b.y));
  const route = l => { let top = null; const {a,b} = l, dx = b.x-a.x, dy = b.y-a.y, len = Math.hypot(dx,dy); for (const v of [0,.08,-.08,.16,-.16,.25,-.25,.36,-.36,.5,-.5]) for (const w of [v, v*.3, -v]) { const c = [a.x+dx*.3-dy*v, a.y+dy*.3+dx*v], d = [a.x+dx*.7-dy*w, a.y+dy*.7+dx*w], p = rim(a,c), q = rim(b,d), near2 = Math.hypot(p[0]-q[0],p[1]-q[1]) < 34; if (near2 && top) continue; if (near2) { c[0] = p[0]+(q[0]-p[0])*.3; c[1] = p[1]+(q[1]-p[1])*.3; d[0] = p[0]+(q[0]-p[0])*.7; d[1] = p[1]+(q[1]-p[1])*.7; } const z = bez(p,c,d,q,16), by = close(all,p,c,d,q,6), zb = frame(z); let hitN = 0; let s = (badge(a,p)||badge(b,q) ? 300 : 0)+ Math.abs(v)*(50+len*.35)+Math.abs(v-w)*40;
      for (let i = 1; i < 16; i++) if (z[i][0] < 0 || z[i][0] > W || z[i][1] < 0 || z[i][1] > H) s += 60;
      for (let i = 1; i < 16; i++) for (const n of by) if ((n !== a && n !== b) ? inBox(z[i][0],z[i][1],n,4) : (i > 1 && i < 15 && inBox(z[i][0],z[i][1],n,-2))) { s += 130; hitN++; }
      for (const m of links) if (m !== l && m.pts) { const near = m.a === a || m.b === b || m.a === b || m.b === a; let x = false; if (apart(zb, m.pb)) {} else for (let i = 1; i < 17 && !x; i += 2) for (let j = 2; j < 17; j += 2) if (cross(z[i-1],z[Math.min(16,i+1)],m.pts[j-2],m.pts[j])) { x = true; break; } if (x) s += near ? 40 : 26; if (Math.hypot(z[8][0]-m.pts[8][0],z[8][1]-m.pts[8][1]) < 9) s += 40; if (Math.hypot(p[0]-m.pts[0][0],p[1]-m.pts[0][1]) < 5) s += 5; }
      if (!top || s < top[0]) top = [s,p,c,d,q,z,hitN]; } [l.cost,l.p,l.c,l.d,l.q,l.pts,l.over] = top; l.pb = frame(l.pts); };
  for (let i = 0; i < 2; i++) for (const l of links) { route(l); yield; } // A link between folders that cannot avoid the pages waits for its file.
  const most = files.length > 60 ? 280 : 460, reach = l => Math.hypot(l.p[0]-l.q[0], l.p[1]-l.q[1]);
  for (const l of links.slice()) if ((l.over || reach(l) > most) && l.a.parent !== l.b.parent) { l.more = true; links.splice(links.indexOf(l),1); extra.push(l); } for (let i = 0; i < 2; i++) for (const l of links) { route(l); yield; } for (const l of extra.slice()) { route(l); yield; if (!l.e.quiet && !l.over && l.cost < 45 && reach(l) < most) { l.more = false; extra.splice(extra.indexOf(l),1); links.push(l); } } for (const e of P.wide.slice(0,24)) if (all.includes(e.a) && all.includes(e.b)) extra.push({e, a:e.a, b:e.b, w:9, more:true}); P.links = [...links, ...extra];
  // Comments: the weightiest become short notes, the others a mark on their file.
  const loose = P.nodes.filter(n => n.kind === 'idea' || n.kind === 'chat').sort((a,b) => (a.kind === 'chat')-(b.kind === 'chat') || b.w-a.w), used = new Set(); let k = 0; P.notes = [];
  const lim = files.length > 40 ? NOTES : files.length > 12 ? 4 : 2;
  for (const n of loose) { const ends = n.ends.map(e => e.o).filter(o => o.x !== undefined); if (!ends.length) continue; const l = links.find(l => ends.includes(l.a) && ends.includes(l.b) && (l.a === ends[0] || l.b === ends[0]) && !used.has(l)); n.on = null; n.host = ends.find(o => !used.has(o)) || ends[0]; n.marked = false;
    if (n.kind === 'idea' && k < lim) { k++; if (l && k%2) { n.on = l; used.add(l); } else used.add(n.host); const ws = (n.name.length > P.type.words ? n.name.slice(0,P.type.words-1).trimEnd()+'\u2026' : n.name).split(' '); /* the card has all of it */ let cut = 1, m = 1e9; for (let i = 1; i <= ws.length; i++) { const w = Math.max(tw(ws.slice(0,i).join(' '),P.type.note), tw(ws.slice(i).join(' '),P.type.note)); if (w < m) { m = w; cut = i; } } n.lines = [ws.slice(0,cut).join(' '), ws.slice(cut).join(' ')].filter(Boolean); n.hw = m/2+10; n.hh = n.lines.length*P.type.note*.61+7.5; P.notes.push(n); }
    else { n.marked = true; n.host = ends[0]; n.host.marks.push(n); } }
  const done = [], onBox = (z,x,y,n,m) => { for (let i = 1; i < z.length; i++) for (const q of [0,.33,.67,1]) if (Math.abs(z[i-1][0]+(z[i][0]-z[i-1][0])*q-x) < n.hw+m && Math.abs(z[i-1][1]+(z[i][1]-z[i-1][1])*q-y) < n.hh+m) return true; return false; };
  const cuts = (a,z,pts) => { for (let i = 1; i < pts.length; i++) if (cross(a,z,pts[i-1],pts[i])) return true; return false; };
  const faults = (n,x,y,a,on,host) => { let s = 0; const z = [x,y]; for (const b of P.tree) { if (onBox(b.pts,x,y,n,3)) s += 15; if (cuts(a,z,b.pts)) s += 1; } for (const l of links) if (l !== on) { if (onBox(l.pts,x,y,n,3)) s += 9; if (cuts(a,z,l.pts)) s += 4; } else if (onBox(l.pts,x,y,n,3)) s += 9;
    for (const m of [...all,...done]) { const w = m.kind === 'file' ? half(m) : m.hw, f = (m.foot||0)/2; if (Math.abs(x-m.x) < w+n.hw+5 && Math.abs(y-m.y-f) < m.hh+f+n.hh+5) s += 400; if (m !== host) for (let q = .1; q < .95; q += .1) if (inBox(a[0]+(x-a[0])*q, a[1]+(y-a[1])*q, m, 1)) { s += 9; break; } }
    for (const f of hubs) for (const k of f.files) if (k !== host && onBox([[f.x,f.y],[k.x,k.y]],x,y,n,2)) s += 9; return s; };
  const tidy = n => faults(n,n.x,n.y,n.at,n.on,n.on ? null : n.host) < 4;
  const retry = function* (n) { // The nearest spot was not clean: try the whole link, then the other files the comment is about.
    let top = null; const L = [n.on, ...links.filter(l => l !== n.on && n.ends.some(e => e.o === l.a) && n.ends.some(e => e.o === l.b))].filter(Boolean), spots = [...L.flatMap((l,i) => [8,6,10,4,12].map(k => [l.pts[k], l, null, i*25])), ...n.ends.map(e => e.o).filter(o => o.kind === 'file' && o.x !== undefined).map((o,i) => [[o.x,o.y], null, o, i*25])];
    for (const [c,on,host,late] of spots) for (let r = 8; r < 190; r += 7) for (let a = (yield, 0); a < 2*PI; a += PI/20) { const x = c[0]+Math.cos(a)*(r+n.hw), y = c[1]+Math.sin(a)*(r+n.hh+(host ? host.hh*.6 : 0)); if (x-n.hw < -10 || x+n.hw > W+10 || y-n.hh < -10 || y+n.hh > H+10) continue; const s0 = r+late; if (top && s0 >= top[0]) continue; const p = host ? rim(host,[x,y],0) : c, s = s0+faults(n,x,y,p,on,host)*60; if (!top || s < top[0]) top = [s,x,y,p,on,host]; }
    if (top) { let h; [n.bad,n.x,n.y,n.at,n.on,h] = top; if (h) n.host = h; } };
  const covers = n => [...all,...done].some(m => { const f = (m.foot||0)/2; return Math.abs(n.x-m.x) < (m.kind === 'file' ? half(m) : m.hw)+n.hw+2 && Math.abs(n.y-m.y-f) < m.hh+f+n.hh+2; });
  for (const n of P.notes) { yield; const t = n.on ? n.on.pts[8] : [n.host.x,n.host.y]; let top = null; for (let r = 24; r < 230; r += 7) for (let a = (yield, 0); a < 2*PI; a += PI/16) { const x = t[0]+Math.cos(a)*(r+n.hw*.7), y = t[1]+Math.sin(a)*(r+n.hh*.5); if (x-n.hw < -6 || x+n.hw > W+6 || y-n.hh < -6 || y+n.hh > H+6) continue; let s = r*1.5;
      for (const m of [...all,...done]) { const w = m.kind === 'file' ? half(m) : m.hw, ox = w+n.hw+8-Math.abs(x-m.x), oy = m.hh+n.hh+8+(m.foot||0)/2-Math.abs(y-m.y-(m.foot||0)/2); if (ox > 0 && oy > 0) s += 500+Math.min(ox,oy)*20; for (const q of [.2,.35,.5,.65,.8]) if ((n.on || m !== n.host) && inBox(t[0]+(x-t[0])*q, t[1]+(y-t[1])*q, m, 2)) s += 600; }
      for (const l of links) if (l !== n.on && l.a !== n.host && l.b !== n.host) for (let i = 2; i < 17; i += 2) if (cross(t,[x,y],l.pts[i-2],l.pts[i])) s += 90;
      const hit = (z,v) => { for (const p of z) if (Math.abs(p[0]-x) < n.hw+4 && Math.abs(p[1]-y) < n.hh+4) s += v; }; for (const l of links) hit(l.pts, 300); for (const b of P.tree) hit(b.pts, 300); for (const f of hubs) for (const m of f.files) for (const u of [.3,.45,.6,.75]) if (Math.abs(f.x+(m.x-f.x)*u-x) < n.hw+3 && Math.abs(f.y+(m.y-f.y)*u-y) < n.hh+3) s += 200; if (!top || s < top[0]) top = [s,x,y]; }
    [n.bad,n.x,n.y] = top; n.at = n.on ? t : rim(n.host,[n.x,n.y],0); if (!tidy(n)) yield* retry(n); if (!covers(n)) { done.push(n); continue; }
    const h = n.ends.map(e => e.o).find(o => o.kind === 'file' && o.x !== undefined); if (h) { n.marked = true; n.on = null; n.lines = null; n.host = h; h.marks.push(n); } else done.push(n); } // No room anywhere: a mark on its page, never a card on top of another.
  P.notes = done;
  // Links that only show on demand go around pages, comments and the project name, and stay on the canvas.
  const B = bounds(P), walls = [...all, ...P.notes]; for (const l of extra) { yield; let top = null; const {a,b} = l, dx = b.x-a.x, dy = b.y-a.y, len = Math.hypot(dx,dy), V = [0,.12,-.12,.26,-.26,.42,-.42,.6,-.6,.85,-.85,1.15,-1.15]; for (const u of [.3,.12,.55]) for (const v of V) for (const w of V) { const c = [a.x+dx*u-dy*v, a.y+dy*u+dx*v], d = [b.x-dx*u-dy*w, b.y-dy*u+dx*w], base = (Math.abs(v)+Math.abs(w))*len*.22+Math.abs(v-w)*len*.12+(u === .3 ? 0 : 8); if (top && base >= top[0]) continue; const p = rim(a,c), q = rim(b,d), z = bez(p,c,d,q,28), by = close(walls,p,c,d,q,5); let s = base, hit = 0; for (let i = 1; i < 28 && (!top || s < top[0]); i++) { const [x,y] = z[i]; if (x < B[0]-6 || x > B[2]+6 || y < B[1]-6 || y > B[3]+6) { s += 160; hit++; } for (const n of by) if (n === a || n === b ? i > 2 && i < 26 && inBox(x,y,n,-1) : inBox(x,y,n,3)) { s += 160; hit++; } } if (!top || s < top[0]) top = [s,p,c,d,q,z.filter((_,i) => !(i%2) || i === 28),hit]; } [l.cost,l.p,l.c,l.d,l.q,l.pts,l.over] = top; if (l.over) around(l, walls, B); }
  seat(files, P);
  P.area = [W,H]; return P;
}
function around(l, walls, B) { // The shortest way through the free space on a fine grid, pulled straight and rounded.
  const G = 9, X = B[0]-9, Y = B[1]-9, cols = Math.ceil((B[2]-X+9)/G), rows = Math.ceil((B[3]-Y+9)/G), {a,b} = l, open = (x,y,m) => { for (const n of walls) if (inBox(x,y,n, n === a || n === b ? 2 : m)) return false; return true; };
  const near = walls.grid ||= (() => { const g = new Uint8Array(cols*rows); for (const n of walls) { const w = Math.max(n.hw, n.nw||0)+7, r1 = Math.min(rows-1, Math.ceil((n.y+n.hh+(n.foot||0)+7-Y)/G)), c0 = Math.max(0, Math.floor((n.x-w-X)/G)), c1 = Math.min(cols-1, Math.ceil((n.x+w-X)/G)); for (let r = Math.max(0, Math.floor((n.y-n.hh-7-Y)/G)); r <= r1; r++) for (let c = c0; c <= c1; c++) if (inBox(X+c*G, Y+r*G, n, 6)) g[r*cols+c]++; } return g; })(); // How many boxes cover each point: the same for every link of the map.
  const free = new Uint8Array(cols*rows); for (let i = 0; i < free.length; i++) { if (!near[i]) { free[i] = 1; continue; } const x = X+i%cols*G, y = Y+Math.floor(i/cols)*G; free[i] = near[i] === inBox(x,y,a,6)+inBox(x,y,b,6) && !inBox(x,y,a,2) && !inBox(x,y,b,2) ? 1 : 0; }
  const ring = n => { const o = []; for (let i = 0; i < free.length; i++) if (free[i]) { const x = X+i%cols*G, y = Y+Math.floor(i/cols)*G; if (inBox(x,y,n,13)) o.push(i); } return o; }, from = ring(a), goal = new Set(ring(b)); if (!from.length || !goal.size) return;
  const cost = new Float64Array(free.length).fill(1e9), back = new Int32Array(free.length).fill(-1), heap = [], put = (v,i) => { let k = heap.push([v,i])-1; while (k) { const p = k-1>>1; if (heap[p][0] <= heap[k][0]) break; [heap[p],heap[k]] = [heap[k],heap[p]]; k = p; } }, pull = () => { const top = heap[0], z = heap.pop(); if (heap.length) { heap[0] = z; let k = 0; for (;;) { let m = k, c = 2*k+1; if (heap[c] && heap[c][0] < heap[m][0]) m = c; if (heap[c+1] && heap[c+1][0] < heap[m][0]) m = c+1; if (m === k) break; [heap[m],heap[k]] = [heap[k],heap[m]]; k = m; } } return top; };
  const guess = i => Math.hypot(X+i%cols*G-b.x, Y+Math.floor(i/cols)*G-b.y); for (const i of from) { cost[i] = Math.hypot(X+i%cols*G-a.x, Y+Math.floor(i/cols)*G-a.y); put(cost[i]+guess(i), i); }
  let end = -1; while (heap.length) { const [,i] = pull(); if (goal.has(i)) { end = i; break; } const cx = i%cols, cy = Math.floor(i/cols); for (let dx = -1; dx < 2; dx++) for (let dy = -1; dy < 2; dy++) { const x = cx+dx, y = cy+dy, j = y*cols+x; if (!dx && !dy || x < 0 || y < 0 || x >= cols || y >= rows || !free[j]) continue; const v = cost[i]+Math.hypot(dx,dy)*G; if (v < cost[j]-.001) { cost[j] = v; back[j] = i; put(v+guess(j), j); } } }
  if (end < 0) return; let p = []; for (let i = end; i >= 0; i = back[i]) p.unshift([X+i%cols*G, Y+Math.floor(i/cols)*G]);
  const sees = (s,q) => { const n = Math.ceil(Math.hypot(q[0]-s[0],q[1]-s[1])/5); for (let i = 0; i <= n; i++) if (!open(s[0]+(q[0]-s[0])*i/n, s[1]+(q[1]-s[1])*i/n, 5)) return false; return true; };
  const o = [p[0]]; let k = 0; while (k < p.length-1) { let j = p.length-1; while (j > k+1 && !sees(p[k],p[j])) j--; o.push(p[j]); k = j; }
  const edge = (n,q) => { const x = clamp(q[0], n.x-n.hw-3, n.x+n.hw+3), y = clamp(q[1], n.y-n.hh-3, n.y+n.hh+(n.foot||0)+3); return [x,y]; }; o[0] = edge(a, o[0]); o[o.length-1] = edge(b, o[o.length-1]);
  const mid = (s,q,r) => { const d = Math.hypot(q[0]-s[0],q[1]-s[1])||1, m = Math.min(r, d/2)/d; return [s[0]+(q[0]-s[0])*m, s[1]+(q[1]-s[1])*m]; }, F = v => `${f1(v[0])} ${f1(v[1])}`; let d = `M${F(o[0])}`; const pts = [o[0]];
  for (let i = 1; i < o.length-1; i++) { const u = mid(o[i],o[i-1],46), v = mid(o[i],o[i+1],46); d += `L${F(u)}Q${F(o[i])} ${F(v)}`; for (const s of [0,.5,1]) pts.push([0,1].map(z => (1-s)*(1-s)*u[z]+2*s*(1-s)*o[i][z]+s*s*v[z])); }
  d += `L${F(o[o.length-1])}`; pts.push(o[o.length-1]); while (pts.length < 17) { let m = 1, g = 0; for (let i = 1; i < pts.length; i++) { const w = Math.hypot(pts[i][0]-pts[i-1][0], pts[i][1]-pts[i-1][1]); if (w > g) { g = w; m = i; } } pts.splice(m, 0, [(pts[m][0]+pts[m-1][0])/2, (pts[m][1]+pts[m-1][1])/2]); }
  l.path = d; l.p = o[0]; l.q = o[o.length-1]; l.pts = pts; l.over = 0; }
const seat = (files, P) => { // A mark sits on the edge of its page, away from the ends of the links and from the notes.
  for (const f of files) { if (!f.marks.length) continue; const ends = P.links.filter(l => !l.more).flatMap(l => l.a === f ? [l.p] : l.b === f ? [l.q] : []), room = ([x,y]) => Math.min(14, ...ends.map(p => Math.hypot(p[0]-x,p[1]-y)), ...P.notes.map(n => Math.max(Math.abs(n.x-x)-n.hw, Math.abs(n.y-y)-n.hh)+4)), spots = [[f.x-f.hw-2,f.y-5], [f.x+f.hw+8,f.y-1], [f.x-3,f.y-f.hh-1]], best = Math.max(...spots.map(room)), spot = spots.find(s => room(s) === best);
    f.marks.forEach((n,i) => { [n.x,n.y] = spot; n.hw = n.hh = 8; n.first = i === 0; }); } };
/* A project with closed folders is its whole arrangement without what is inside them: nothing else moves, and opening a
   folder again puts its files back where they were. */
function folded(W, ids) {
  const twin = new Map(W.nodes.map(n => [n, {...n, el:null, nm:null, marks:[]}])), t = n => n && twin.get(n), ties = new Map(), E = e => { if (!ties.has(e)) ties.set(e, {...e, a:t(e.a), b:t(e.b)}); return ties.get(e); }, inside = n => { for (let p = n.parent; p; p = p.parent) if (ids.has(p.id)) return true; return false; }, seen = n => n.x !== undefined && !inside(n);
  for (const [n,c] of twin) { c.parent = t(n.parent); c.kids = n.kids.map(t); c.ends = n.ends.map(({o,e}) => ({o:t(o), e:E(e)})); c.host = t(n.host); if (n.kind !== 'folder' && n.kind !== 'core' && n.kind !== 'file') continue; if (!seen(n)) c.x = undefined; if (!n.files) continue; const shut = ids.has(n.id) || !seen(n); c.files = shut ? [] : n.files.map(t); c.sub = shut ? [] : n.sub.map(t); if (ids.has(n.id)) c.text = `${n.tag}  ${count(n)}`; }
  const links = new Map(W.links.filter(l => seen(l.a) && seen(l.b)).map(l => [l, {...l, e:E(l.e), a:t(l.a), b:t(l.b)}])), Q = {...W, whole:W, nodes:[...twin.values()], by:new Map([...W.by].map(([k,n]) => [k,t(n)])), root:t(W.root), shut:new Set([...ids].map(id => t(W.by.get(id)))), wide:W.wide.map(E), flows:W.flows.map(f => ({...f, steps:f.steps.map(s => ({...s, n:t(s.n)}))})), tree:W.tree.filter(b => seen(b.b)).map(b => ({...b, a:t(b.a), b:t(b.b)})), links:[...links.values()], notes:[]};
  const lost = []; for (const n of W.notes) { const c = t(n); c.on = links.get(n.on) || null; if (n.on ? c.on : seen(n.host)) Q.notes.push(c); else lost.push(n); }
  for (const n of W.nodes) for (const m of n.marks || []) seen(n) ? t(n).marks.push(t(m)) : lost.push(m);
  const pages = new Set(); for (const n of lost) { const c = t(n), h = n.ends.map(e => e.o).find(o => o.kind === 'file' && seen(o)); c.on = null; c.x = undefined; c.marked = !!h; if (h) { c.host = t(h); c.host.marks.push(c); pages.add(c.host); } } // A comment about something else too goes on as a mark there.
  seat([...pages], Q); return Q; }
const count = n => n.kind === 'file' ? 1 : n.kids.reduce((s,k) => s+(k.kind === 'idea' || k.kind === 'chat' ? 0 : count(k)), n.more?.length || 0);
const curve = (p,c,d,q) => `M${f1(p[0])} ${f1(p[1])}C${f1(c[0])} ${f1(c[1])} ${f1(d[0])} ${f1(d[1])} ${f1(q[0])} ${f1(q[1])}`;

/* ---------- Drawing ---------- */
const PAGE = 'M-11-26H17.5Q20-26 20-23.5V23.5Q20 26 17.5 26H-17.5Q-20 26-20 23.5V-17Z', FOLD = 'M-11-26V-19.5Q-11-17-13.5-17H-20Z';
const BUBBLE = 'M-5-8H5Q9-8 9-4V1Q9 5 5 5H1L-4 9.5V5H-5Q-9 5-9 1V-4Q-9-8-5-8Z', ICONS = window.MEMORIE_ICONS || {}, iconOf = n => { const k = window.memorieIcon?.(n.name); return ICONS[k] ? k : null; };
const media = matchMedia('(prefers-color-scheme:dark)'), dark = () => media.matches;
const defs = () => { const t = dark() ? 'dark' : 'light'; $('#defs').innerHTML = Object.entries(ICONS).map(([k,i]) => `<symbol id="i-${k}" viewBox="${Array.isArray(i.box) ? i.box.join(' ') : typeof i.box === 'number' ? `0 0 ${i.box} ${i.box}` : i.box}">${i[t]}</symbol>`).join(''); };
const logo = (n,x,y,s) => { const k = iconOf(n); return k ? `<use href="#i-${k}" x="${x}" y="${y}" width="${s}" height="${s}"/>` : `<path d="M${x+2} ${y+4}h${s-4}M${x+2} ${y+8}h${s-7}" stroke="var(--soft)"/>`; };
function glyph(n, mini) {
  if (n.kind === 'idea') return `<circle class="fruit" r="8"/>`; if (n.kind === 'chat') return `<path class="bub" d="${BUBBLE}"/>`;
  return `${mini ? '' : `<path class="cast" transform="translate(0 3)" d="${PAGE}"/><path class="cast" transform="translate(0 1.4)" d="${PAGE}"/>`}<path class="page" d="${PAGE}"/><path class="fold" d="${FOLD}"/>${mini ? logo(n,-4,-22,21) : logo(n,-3,-22,19)}`; }
const FOLDER = 'M-17-11.5Q-17-14-14.5-14H-6Q-4.6-14-3.7-13L-1.8-10.5H14.5Q17-10.5 17-8V10Q17 12.5 14.5 12.5H-14.5Q-17 12.5-17 10Z', FLAP = 'M-17-5.5H17V10Q17 12.5 14.5 12.5H-14.5Q-17 12.5-17 10Z';
const at = n => `transform="translate(${f1(n.x)} ${f1(n.y)})"`;
function nodeSvg(n, mini) {
  const open = `<g class="n ${n.kind}${n.lines && !n.marked ? ' note' : ''}" data-id="${esc(n.id)}" tabindex="-1" role="button" aria-label="${esc(n.name.slice(0,200))}"`;
  if (n.kind === 'core') return `<g class="n core" data-id="/" tabindex="-1" role="button" aria-label="${esc(n.name)}" ${at(n)}><rect class="cast" x="${f1(-n.hw)}" y="${f1(-n.hh+5)}" width="${f1(n.hw*2)}" height="${f1(n.hh*2-5)}" rx="13"/><rect class="hub" x="${f1(-n.hw)}" y="${f1(-n.hh+3)}" width="${f1(n.hw*2)}" height="${f1(n.hh*2-6)}" rx="13"/><text class="title" font-size="${n.type}" y="${f1(n.type*.34)}" xml:space="preserve">${esc(n.text)}</text></g>`;
  if (n.kind === 'folder') return `${open} ${at(n)}><rect class="hit" x="${f1(-n.hw-3)}" y="-28" width="${f1(n.hw*2+6)}" height="56" rx="8"/><g transform="translate(0 -9)"><path class="cast" transform="translate(0 2.5)" d="${FOLDER}"/><path class="back" d="${FOLDER}"/><path class="flap" d="${FLAP}"/></g><text class="fn" font-size="${n.type}" y="${f1(6+n.type)}" xml:space="preserve">${esc(n.text)}</text></g>`;
  if (n.kind !== 'file') { if (mini && n.marked) return ''; if (n.marked) return n.first ? `${open} ${at(n)}><circle class="hit" r="11"/><path class="bub" transform="scale(.82)" d="${BUBBLE}"/></g>` : '';
    return `${open} ${at(n)}><rect class="cast" x="${f1(-n.hw)}" y="${f1(-n.hh+2.5)}" width="${f1(n.hw*2)}" height="${n.hh*2}" rx="7"/><rect class="slip" x="${f1(-n.hw)}" y="${-n.hh}" width="${f1(n.hw*2)}" height="${n.hh*2}" rx="7"/>${n.lines.map((l,i) => `<text font-size="${n.type}" y="${f1((i-(n.lines.length-1)/2)*n.type*1.22+n.type*.35)}">${esc(l)}</text>`).join('')}</g>`; }
  const fs = n.size ? Math.min(11.6/Math.pow(n.s,.45), 36/tw(n.size,1)) : 0; n.fs = fs*n.s;
  return `${open} ${at(n)}><g transform="scale(${n.s.toFixed(3)})">${glyph(n, mini)}${n.size && !mini ? `<text class="kb" font-size="${fs.toFixed(2)}" x="0" y="20">${esc(n.size)}</text>` : ''}</g>${mini ? '' : `${n.err ? `<g class="bad" transform="translate(${f1(-n.hw+1)} ${f1(-n.hh+2)})"><circle r="8"/><text font-size="11.4" y="4">${n.err}</text></g>` : ''}`}</g>`; }
const twigEnd = (f,n) => { const dx = f.x-n.x, dy = f.y-n.y; let y = n.y, x = n.x; if (n.label && dy > 0) { const k = Math.min((n.hh+n.foot+2)/dy, (n.nw+3)/Math.abs(dx||1e-6)); if (k < 1 && dy*k > n.hh) { x = n.x+dx*k; y = n.y+dy*k; } } return `${f1(x)} ${f1(y)}`; };
const shown = P => P.nodes.filter(n => n.x !== undefined);
const heft = l => clamp(.9+l.w/15, 1, 2.6);
const linkSvg = (l,i,mini) => `<g class="link${l.more ? ' more' : l.w < 9 ? ' minor' : ''}" data-l="${i}"><path class="gap" d="${l.path || curve(l.p,l.c,l.d,l.q)}"/>${mini ? '' : `<path class="reach" d="${l.path || curve(l.p,l.c,l.d,l.q)}"/>`}<path d="${l.path || curve(l.p,l.c,l.d,l.q)}" stroke-width="${heft(l).toFixed(2)}"/><circle cx="${f1(l.p[0])}" cy="${f1(l.p[1])}" r="${(1.7+heft(l)*.45).toFixed(2)}"/><circle cx="${f1(l.q[0])}" cy="${f1(l.q[1])}" r="${(1.7+heft(l)*.45).toFixed(2)}"/></g>`;
const drawing = (P, mini) => { const L = shown(P), rank = n => ({core:0,folder:1,file:2}[n.kind] ?? 3), hubs = L.filter(n => n.files);
  return `<g class="tree">${hubs.flatMap(f => f.files.map(n => `<path class="twig" data-t="${esc(n.id)}" d="M${f1(f.x)} ${f1(f.y)}L${twigEnd(f,n)}"/>`)).join('')}${P.tree.map(b => `<path class="limb" data-b="${esc(b.b.id)}" d="${curve(b.pts[0],b.c,b.d,b.pts[24])}" stroke-width="${b.a === P.root ? 6 : 4.5}"/>`).join('')}</g>
  <g class="links">${P.links.map((l,i) => linkSvg(l,i,mini)).join('')}</g><g class="stems">${P.notes.map(n => `<g data-s="${esc(n.id)}"><path d="M${f1(n.at[0])} ${f1(n.at[1])}L${f1(n.x)} ${f1(n.y)}"/>${n.on ? `<circle cx="${f1(n.at[0])}" cy="${f1(n.at[1])}" r="3.6"/>` : ''}</g>`).join('')}</g>${L.sort((a,b) => rank(a)-rank(b)).map(n => nodeSvg(n,mini)).join('')}${mini ? '' : `<g class="names">${L.filter(n => n.kind === 'file').map(n => `<text class="nm" ${at(n)} data-n="${esc(n.id)}">${esc(n.tag)}</text>`).join('')}</g>`}`; };
const bounds = P => { const b = [1e9,1e9,-1e9,-1e9]; for (const n of shown(P)) { const w = n.label ? Math.max(n.hw, n.nw) : n.hw; b[0] = Math.min(b[0],n.x-w); b[1] = Math.min(b[1],n.y-n.hh); b[2] = Math.max(b[2],n.x+w); b[3] = Math.max(b[3],n.y+n.hh+(n.foot||0)); } return b; };

/* ---------- State ---------- */
let SRC = window.MEMORIE || []; const cache = new Map(), load = id => { if (!cache.has(id)) { const s = SRC.find(p => p.id === id); if (!s) return null; cache.set(id, parse(s)); } return cache.get(id); }, ready = P => { if (P && !P.area) { stop(P); grow(P); P.fixed = null; } return P; };
const sheet = id => { let P = ready(load(id)); if (P?.fold) { const ids = new Set(P.fold.filter(f => P.by.get(f)?.kind === 'folder')); P.fold = null; if (ids.size) cache.set(id, P = folded(P, ids)); } return P; };
const S = {P:null, v:{x:0,y:0,k:1}, sel:null, hover:null, q:'', live:[]}, map = $('#map'), world = $('#world'), card = $('#panel'), tip = $('#tip'), q = $('#q'); let anim = 0, nameK = 0, nameAt = 0;
const size = () => { const r = $('main').getBoundingClientRect(); return [r.width, r.height]; };
const hits = () => { const t = plain(S.q.trim()); return t ? S.live.filter(n => n.kind !== 'core' && (plain(n.name).includes(t) || n.more?.some(m => plain(m).includes(t)))).sort((a,b) => (b.w||0)-(a.w||0)) : []; };
const errorText = n => `<b>${n || 'No'}</b> ${n === 1 ? 'error' : 'errors'}`;
const ERRORS = {kind:'errors'}; // The counter as something that can be pointed at: it lights the files that have errors now.
function focusOf(t) { // What belongs to the thing under the pointer: nodes, links, branches and spokes that stay lit.
  const P = S.P, lit = new Set([t]), on = new Set(), limbs = new Set(), twigs = new Set(), group = t.kind === 'folder', F = {lit, on, limbs, twigs, dim:true};
  const notesOf = has => { for (const n of P.notes) if (n.on ? on.has(n.on) && (group || has(n.on.a) || has(n.on.b)) : has(n.host)) lit.add(n); };
  if (t.steps) { lit.delete(t); const L = t.steps.map(s => s.n).filter(n => n?.x !== undefined).slice(0, S.step); L.forEach((n,i) => { lit.add(n); if (i) for (const l of P.links) if (l.a === n && l.b === L[i-1] || l.b === n && l.a === L[i-1]) on.add(l); }); return F; }
  if (t === ERRORS) { lit.delete(t); for (const n of S.live) if (n.err) { lit.add(n); for (const m of n.marks) lit.add(m); } return F; }
  if (t.pts) { on.add(t); lit.delete(t); lit.add(t.a); lit.add(t.b); for (const n of P.notes) if (n.on === t) lit.add(n); }
  else if (t.kind === 'core') { for (const b of P.tree) if (b.a === t) { limbs.add(b.b.id); lit.add(b.b); } }
  else if (group) { const own = new Set(), walk = f => { lit.add(f); limbs.add(f.id); for (const k of f.files || []) { own.add(k); lit.add(k); twigs.add(k.id); } for (const k of f.sub || []) walk(k); }; walk(t);
    for (const l of P.links) if (own.has(l.a) || own.has(l.b)) { on.add(l); lit.add(l.a); lit.add(l.b); }
    for (let f = t; f.parent; f = f.parent) { limbs.add(f.id); lit.add(f.parent); } notesOf(n => own.has(n)); }
  else if (t.kind === 'file') { lit.add(t.parent); twigs.add(t.id); for (const l of P.links) if (l.a === t || l.b === t) { on.add(l); lit.add(l.a); lit.add(l.b); } notesOf(n => n === t); }
  else { for (const {o} of t.ends) if (o.x !== undefined) lit.add(o); if (t.host) lit.add(t.host); for (const l of P.links) if (lit.has(l.a) && lit.has(l.b)) on.add(l); }
  for (const n of [...lit]) if (n.kind === 'file') for (const m of n.marks) lit.add(m); // A mark is part of its page.
  return F; }
const marked = () => S.live.some(n => n.err); // Errors can be in files outside the map: then nothing is lit.
function paint() {
  const P = S.P; if (!P) return; const found = S.q.trim() && !S.flow ? hits() : null, t = S.flow ||  S.sel || (S.pin && marked() ? ERRORS : found?.length ? null : S.hover?.kind === 'core' || S.hover === ERRORS && !marked() ? null : S.hover);
  const F = t ? focusOf(t) : {lit:new Set(found || []), on:new Set(), limbs:new Set(), twigs:new Set()}; S.route = [];
  if (S.sel) for (const k of F.on) S.route.push(...k.pts);
  map.classList.toggle('focus', !!(t || found?.length)); map.classList.toggle('errs', t === ERRORS); $('#errors').setAttribute('aria-pressed', !!S.pin); const E = S.els;
  E.links.forEach((g,i) => g.classList.toggle('lit', F.on.has(P.links[i]))); E.stems.forEach(([g,n]) => g.classList.toggle('lit', F.lit.has(n)));
  E.limbs.forEach(g => g.classList.toggle('lit', F.limbs.has(g.dataset.b))); E.twigs.forEach(g => g.classList.toggle('lit', F.twigs.has(g.dataset.t)));
  for (const n of S.live) if (n.el) { n.el.classList.toggle('lit', F.lit.has(n)); n.el.classList.toggle('sel', n === S.sel); }
  S.lit = t || found?.length ? F.lit : null; names(); $('#hits').textContent = found ? found.length || 'Nothing found' : ''; tipAt(); state3(); near3(found); }
let close3 = ''; function near3(found) { // What is opened or found comes near, and the view goes back when it is let go.
  const ids = S.sel ? [S.sel.id] : found?.length ? found.map(n => n.id) : null, key = S.P.id+(ids ? '\n'+ids.join('\n') : ''); if (!D3 || key === close3) return; close3 = key; D3.show(ids); }
function tipAt() { const over = S.hover?.pts && S.hover.e?.why ? S.hover.e : null; if (over && S.mouse) { tip.hidden = false; tip.textContent = `${over.why}\n${byName(over.by)}`; const [w] = size(), [x,y] = S.mouse; tip.style.left = clamp(x+14, 6, w-tip.offsetWidth-6)+'px'; tip.style.top = (y-tip.offsetHeight-12 < 6 ? y+18 : y-tip.offsetHeight-12)+'px'; return; }
  const n = S.tip, hub = n?.kind === 'folder' || n?.kind === 'core', weight = hub ? S.P.sizes?.[n.kind === 'core' ? '' : n.id] : '', left = hub && !S.P.shut.has(n) && n.more ? n.more.length : 0; tip.hidden = !n || n === S.sel || !(n.marked || weight || left || n.kind === 'file' && (n.tag !== n.name || !n.nm?.classList.contains('on'))); tip.classList.toggle('weight', !!weight && !tip.hidden); if (tip.hidden) return;
  tip.textContent = n.marked ? n.host.marks.map(m => m.name.length > 120 ? m.name.slice(0,119).trimEnd()+'\u2026' : m.name).join('\n') : hub ? weight || '' : n.name; if (left) { const small = document.createElement('small'); small.textContent = `${left} small ${left === 1 ? 'file is' : 'files are'} not drawn`; tip.append(small); } const {x,y,k} = S.v, [w] = size(), tw2 = tip.offsetWidth, b = D3 ? box3(n) : {x:n.x*k+x, y:n.y*k+y, h:n.hh*2*k}; if (!b) { tip.hidden = true; return; } let ty = b.y-b.h/2-8-tip.offsetHeight; if (ty < 6) ty = b.y+b.h/2+10; tip.style.left = clamp(b.x-tw2/2, 6, w-tw2-6)+'px'; tip.style.top = ty+'px'; }
function names() { // The main files are always named, every file once there is room or when it stands out.
  const k = S.v.k, big = k > S.k0*1.6, size = l => Math.min(l, 13/k); for (const n of S.live) if (n.kind === 'file' && n.el) { n.nm.classList.toggle('on', !!(n.label || big || S.lit?.has(n))); n.nm.classList.toggle('lit', !!S.lit?.has(n)); if (nameAt !== k) { const fs = size(n.ls); n.nm.setAttribute('font-size', fs.toFixed(2)); n.nm.setAttribute('y', f1(n.hh+fs*1.12+.6)); n.el.querySelector('.kb').style.display = n.fs*k < 5.5 ? 'none' : ''; } } nameAt = k; }
function view(v) { S.v = v; world.setAttribute('transform', `translate(${v.x} ${v.y}) scale(${v.k})`); place(); tipAt(); if (Math.abs(v.k/nameK-1) > .04) { nameK = v.k; names(); } }
const still = matchMedia('(prefers-reduced-motion:reduce)');
function go(to) { cancelAnimationFrame(anim); if (still.matches) { S.to = null; return view(to); } const from = S.v, t0 = performance.now(); S.to = to; const step = t => { const p = clamp((t-t0)/240,0,1), e = 1-(1-p)**3; view({x:from.x+(to.x-from.x)*e, y:from.y+(to.y-from.y)*e, k:from.k+(to.k-from.k)*e}); if (p < 1) anim = requestAnimationFrame(step); else S.to = null; }; anim = requestAnimationFrame(step); }
const corner = () => { const [w] = size(), c = $('#facts'); return {l:w-14-c.offsetWidth, b:14+c.offsetHeight}; };
function fit() { // The whole map, kept clear of the counter in the corner. Closed folders keep their room, so opening one does not move the rest.
  const [w,h] = size(), P = S.P.whole || S.P, b = bounds(P), c = corner(), L = shown(P), make = (W,top,k0) => { const k = Math.min((W-44)/(b[2]-b[0]), (h-82-top)/(b[3]-b[1]), MAX), room = top || (b[3]-b[1])*k > h-160 ? 46 : 0; return {k, x:W/2-(b[0]+b[2])/2*k, y:top+(h-room-top)/2-(b[1]+b[3])/2*k}; };
  const clear = v => !L.some(n => (n.x+Math.max(n.hw, n.label ? n.nw : 0))*v.k+v.x > c.l-14 && (n.y-n.hh)*v.k+v.y < c.b+14);
  const first = make(w,0); if (clear(first)) return first; const all = []; for (let x = 0; x <= c.b+140; x += 10) for (let y = 0; y <= c.b+20; y += 10) { const v = make(w-x,y); if (clear(v)) all.push([v.k-(x+y)*.0002,v]); } return all.length ? all.sort((p,q) => q[0]-p[0])[0][1] : make(w,c.b); }
const whole = () => S.full = fit(), atRest = () => { const v = S.to || S.v, f = S.full; return !!f && Math.abs(v.k/f.k-1) < .001 && Math.hypot(v.x-f.x, v.y-f.y) < 1; };
const zoom = (x,y,f,soft) => { const v = S.to || S.v, k = clamp(v.k*f,.3,6), r = k/v.k, to = {k, x:x-(x-v.x)*r, y:y-(y-v.y)*r}; if (soft) go(to); else { cancelAnimationFrame(anim); S.to = null; view(to); } };

/* ---------- The map in 3D ----------
   The same nodes and links, drawn by map3d.js. The SVG map stays underneath, unseen: it carries the keyboard focus
   and takes over when 3D is not available. Adding ?flat to the address keeps the SVG map. */
let D3 = null, follow = 0; const box3 = n => { try { const b = D3 && D3.screen(n.id); return b && isFinite(b.x) && isFinite(b.y) ? b : null; } catch { return null; } };
function scene() { const P = S.P, L = S.live.filter(n => !n.marked || n.first), folder = n => n?.kind === 'folder' ? n.id : null, deep = n => { let d = 0; for (let p = n.parent; p; p = p.parent) d++; return d; };
  const nodes = L.map(n => ({id:n.id, kind:n.marked ? 'chat' : n.kind, name:n.text && n.files ? n.text : n.marked || n.lines ? n.name : n.tag, x:n.x, y:n.y, w:n.hw*2, h:n.hh*2, size:n.size || '', icon:n.kind === 'file' ? iconOf(n) : null, err:n.err || 0, label:n.kind !== 'file' || !!n.label, reach:Math.max(n.hw, n.label ? n.nw : 0), foot:n.foot || 0, type:n.type, group:folder(n.kind === 'file' || n.kind === 'folder' ? n.parent : n.host?.parent), page:n.marked ? n.host.id : null, text:n.lines && !n.marked ? n.lines.join(' ') : '', depth:deep(n)}));
  const links = [...P.tree.map(b => ({a:b.a.id, b:b.b.id, kind:'branch', w:b.a === P.root ? 6 : 4.5, rest:true})), ...L.filter(n => n.files).flatMap(f => f.files.map(n => ({a:f.id, b:n.id, kind:'twig', w:2, rest:true}))), ...P.links.map(l => ({a:l.a.id, b:l.b.id, kind:'link', w:heft(l), rest:!l.more, why:!!l.e?.why, fresh:!!S.news?.ties.has(l.a.id+'>'+l.b.id)})), ...L.filter(n => n.host && n.kind !== 'file').map(n => ({a:n.id, b:n.host.id, kind:'stem', w:1.2, rest:true}))];
  if (S.news) { for (const n of nodes) n.fresh = S.news.ids.has(n.id); for (const n of S.news.gone) { nodes.push({id:n.id, kind:n.marked ? 'chat' : n.kind, name:n.text && n.files ? n.text : n.tag, x:n.x, y:n.y, w:n.hw*2, h:n.hh*2, size:n.size || '', icon:n.kind === 'file' ? iconOf(n) : null, err:0, label:!!n.label, group:folder(n.parent), text:n.lines && !n.marked ? n.lines.join(' ') : '', gone:true}); if (n.kind === 'file') links.push({a:n.parent.id, b:n.id, kind:'twig', w:2, rest:true}); } }
  return {id:P.id, name:P.name, nodes, links, whole:P.whole ? shown(P.whole).filter(n => !n.marked || n.first).map(n => ({id:n.id, kind:n.marked ? 'chat' : n.kind, x:n.x, y:n.y, w:n.hw*2, h:n.hh*2, group:folder(n.kind === 'file' || n.kind === 'folder' ? n.parent : n.host?.parent), page:n.marked ? n.host.id : null, reach:Math.max(n.hw, n.label ? n.nw : 0), foot:n.foot || 0})) : null}; }
const past = new Set(), drop = d => { past.delete(d); d.view.destroy(); d.layer.remove(); }; let shown3 = null; // The map in use: its view, its layer and whether it has been drawn.
function unmount3() { cancelAnimationFrame(follow); for (const d of past) drop(d); if (shown3) { const d = shown3; shown3 = D3 = null; d.view.destroy(); } $('#space').replaceChildren(); $('#project').classList.remove('three'); }
function mount3(keep, other) { // The new version is drawn underneath and shown once its logos are ready. Until then the last one that was drawn stays.
  const old = keep && D3 ? shown3 : null, from = old && !other ? old.view.leaveOff() : undefined; if (old) { if (old.drawn || !past.size) { for (const d of past) drop(d); past.add(old); } else drop(old); shown3 = D3 = null; } else unmount3();
  if (!window.MemorieMap3D?.mount || /[?&]flat\b/.test(location.search)) return; const P = S.P, node = id => S.P === P && id != null ? P.by.get(id) : null;
  $('#project').classList.add('three'); const layer = document.createElement('div'); layer.className = 'layer'; $('#space').prepend(layer);
  try { D3 = window.MemorieMap3D.mount(layer, scene(), {hover:id => { if (S.P === P) hover(node(id) || S.over || null); }, link:l => { if (S.P !== P) return; S.over = l ? P.links.find(k => k.a.id === l.a && k.b.id === l.b) : null; hover(S.over || S.tip || null); }, select:id => { if (S.P === P) act(node(id)); }, corner:() => { const c = $('#facts'); return c.hidden ? [0,0] : [14+c.offsetWidth, 14+c.offsetHeight]; }, folder:id => { const f = node(id); if (f?.kind === 'folder') act(f); }}, from); } catch { D3 = null; }
  if (!D3) return unmount3(); const me = shown3 = {view:D3, layer, drawn:false}; if (!old && !still.matches) layer.style.opacity = 0;
  D3.ready.then(() => { me.drawn = true; if (layer.style.opacity) { layer.style.opacity = ''; layer.animate({opacity:[0,1]}, 150); } if (shown3 === me) for (const d of past) drop(d); }); state3(); }
function state3() { if (!D3) return; const t = S.sel || S.hover, ids = S.lit ? new Set([...S.lit].filter(n => n.id).map(n => n.id)) : null; D3.setState({lit:ids, selected:S.sel ? S.sel.id : null, focus:t && t.id ? t.id : null}); cancelAnimationFrame(follow); if (S.sel || S.tip) chase(); }
function chase() { // While the camera moves the card keeps its place beside the node; once it rests it looks for a free spot again.
  let last = '', quietAt = 0, off = null; const step = () => { if (!D3 || !S.sel && !S.tip || window.MemorieRest.still) return; const n = S.sel || S.tip, b = box3(n), now = b ? `${b.x.toFixed(1)},${b.y.toFixed(1)},${b.w.toFixed(1)}` : '';
    if (now !== last) { if (S.sel && b) { if (!off || !last) { place(); off = [S.at[0]-b.x, S.at[1]-b.y]; } else { const [w,h] = size(); card.style.left = clamp(off[0]+b.x,14,w-card.offsetWidth-14)+'px'; card.style.top = clamp(off[1]+b.y,14,h-card.offsetHeight-14)+'px'; } } tipAt(); last = now; quietAt = performance.now(); }
    else if (quietAt && performance.now()-quietAt > 160) { quietAt = 0; if (S.sel && b) { place(); off = [S.at[0]-b.x, S.at[1]-b.y]; } }
    follow = requestAnimationFrame(step); }; follow = requestAnimationFrame(step); }

/* ---------- Card ---------- */
function place() { // The nearest free spot that hides neither the node nor its lit path.
  const n = S.sel; if (!n) return; const b3 = D3 && box3(n); if (D3 && !b3) return; const [w,h] = size(), {x,y,k} = S.v, cw = card.offsetWidth, ch = card.offsetHeight, cx = b3 ? b3.x : n.x*k+x, cy = b3 ? b3.y : n.y*k+y, hw = b3 ? b3.w/2 : n.hw*k, hh = b3 ? b3.h/2 : n.hh*k, near = [...S.lit || []].filter(o => o !== n && o.el).map(o => b3 ? box3(o) : {x:o.x*k+x, y:o.y*k+y, w:o.hw*2*k, h:o.hh*2*k}).filter(Boolean), wires = b3 ? [] : S.route.map(p => [p[0]*k+x, p[1]*k+y]);
  const cor = corner(); let best = null; const xs = [cx+hw+18, cx-hw-18-cw, cx-cw/2], ys = [cy-ch/2, cy-hh, cy-ch-hh-18, cy+hh+18]; for (let a = 14; a <= w-cw-14; a += 28) xs.push(a); for (let b = 14; b <= h-ch-14; b += 28) ys.push(b);
  for (const a of xs) for (const b of ys) { const l = clamp(a,14,w-cw-14), t = clamp(b,14,h-ch-14); if (l+cw > cor.l-12 && t < cor.b+12) continue; if (l+cw > w-116 && t+ch > h-54 || l < tools.offsetWidth+26 && t+ch > h-54) continue;
    let bad = Math.hypot(Math.max(l-cx-hw,0,cx-hw-l-cw), Math.max(t-cy-hh,0,cy-hh-t-ch)); if (cx+hw+12 > l && cx-hw-12 < l+cw && cy+hh+12 > t && cy-hh-12 < t+ch) bad += 5000; for (const [px,py] of wires) if (px > l-16 && px < l+cw+16 && py > t-14 && py < t+ch+14) bad += 60;
    for (const o of near) if (Math.abs(o.x-l-cw/2) < cw/2+o.w/2 && Math.abs(o.y-t-ch/2) < ch/2+o.h/2+8) bad += 900;
    if (S.at && Math.hypot(S.at[0]-l,S.at[1]-t) < 40) bad -= 10; if (!best || bad < best[0]) best = [bad,l,t]; }
  S.at = [best[1],best[2]]; S.bad = best[0]; card.style.left = best[1]+'px'; card.style.top = best[2]+'px'; }
const flowRow = f => `<button class="flow" type="button" data-flow="${esc(f.name)}"><svg viewBox="0 0 16 16" aria-hidden="true"><circle cx="3.5" cy="4" r="1.7"/><circle cx="12.5" cy="12" r="1.7"/><path d="M5.200 4H9q2.500 0 2.500 2.500V10"/></svg><span>${esc(f.name)}</span></button>`, CLOSE = '<button class="close" type="button" aria-label="Close"><svg viewBox="0 0 16 16"><path d="m4 4 8 8M12 4l-8 8"/></svg></button>';
let walk = 0; function openFlow(f) { clearInterval(walk); S.flow = f || null; S.sel = null; S.pin = false; calm(); if (!f) { card.classList.remove('path'); openCard(); return paint(); }
  const L = f.steps.filter(s => s.n?.x !== undefined); S.step = still.matches ? L.length : 1; card.hidden = false; card.classList.add('path'); card.style.left = card.style.top = '14px';
  card.innerHTML = `${CLOSE}<header><h1>${esc(f.name)}</h1></header>${f.why ? `<p class="last">${esc(f.why)}</p>` : ''}<ol>${f.steps.map(s => `<li><button type="button" data-step="${esc(s.n?.id || '')}" ${s.n ? '' : 'disabled'}><b>${esc(String(s.path).split('/').pop())}</b><span>${esc(s.does || '')}</span></button></li>`).join('')}</ol><p class="by">${esc(byName(f.author))}</p>`;
  const mark = () => { const lit = new Set(L.slice(0,S.step)); [...card.querySelectorAll('li')].forEach((li,i) => li.classList.toggle('on', lit.has(f.steps[i]))); paint(); }; mark();
  walk = setInterval(() => { if (S.step >= L.length) return clearInterval(walk); S.step++; window.MemorieRest.news(); mark(); }, 620); }
function openCard() { const n = S.sel; if (S.flow) return; card.classList.remove('path'); card.hidden = !n; if (!n) return; const own = S.P.flows.filter(f => f.steps.some(s => s.n === n));
  const pic = n.kind === 'file' && iconOf(n) ? `<svg aria-hidden="true"><use href="#i-${iconOf(n)}" width="22" height="22"/></svg>` : `<svg viewBox="-10 -11 20 22" aria-hidden="true">${n.kind === 'file' ? `<g transform="scale(.4)"><path class="page" d="${PAGE}"/></g>` : glyph(n)}</svg>`;
  card.innerHTML = `${CLOSE}<div class="all"><header>${pic}<h1${n.name.length+(n.text || '').length > 160 ? ' class="long"' : ''}>${esc(n.name)}</h1></header>${n.about ? `<p class="about">${esc(n.about.purpose)}<small>${esc(byName(n.about.author))}${n.about.old ? ', may be old' : ''}</small></p>` : ''}${n.kind === 'idea' ? '' : `<div class="nums"><span><b>${n.times}</b>${n.times === 1 ? 'change' : 'changes'}</span>${n.size ? `<span><b>${esc(n.size)}</b>size</span>` : ''}</div>`}${n.err ? `<p class="why"><b>${n.err} ${n.err === 1 ? 'error' : 'errors'}:</b> ${esc(n.why)}</p>` : ''}${n.text ? `<p class="last">${esc(n.text)}</p>` : ''}<p class="by">${esc([WHO[n.who], ago(n.when)].filter(Boolean).join(', '))}</p>${n.kind === 'idea' && n.note ? `<button class="done" type="button">${/^(todo|task)$/i.test(n.what) ? 'Mark as done' : 'No longer true'}</button>` : ''}${own.length ? `<div class="flows">${own.slice(0,4).map(flowRow).join('')}</div>` : ''}</div>`; }
function select(n) { clearInterval(walk); shutErrors(); S.flow = null; S.sel = n; S.hover = null; S.pin = false; clearTimeout(wait); S.at = null; openCard(); paint(); place(); remember(); if (n) reveal(n); }
function reveal(n) { const [w,h] = size(), v = S.to || S.v, x = n.x*v.k+v.x, y = n.y*v.k+v.y, dx = clamp(x,60,w-60)-x, dy = clamp(y,60,h-60)-y; if (dx || dy) go({k:v.k, x:v.x+dx, y:v.y+dy}); }
card.addEventListener('click', e => { if (e.target.closest('.close')) return select(null); const f = e.target.closest('[data-flow]'), s = e.target.closest('[data-step]'); if (f) return openFlow(S.P.flows.find(x => x.name === f.dataset.flow)); if (s) return select(S.P.by.get(s.dataset.step) || null); const b = e.target.closest('.done'); if (b) { b.disabled = true; send({cmd:'note_status', project:S.P.id, note:S.sel.note, status:'stale'}); } });
let going = 0, coming = null; // The turn, and the project being prepared to be shown.
let quietly = false; // Focus that only follows a click lights nothing.
function act(n, key) { if (n?.kind !== 'folder') return select(n && n.kind !== 'core' ? n : null); if (coming !== null) return; // The page is leaving.
  const W = S.P.whole || S.P, ids = new Set([...S.P.shut].map(f => f.id)); ids.has(n.id) ? ids.delete(n.id) : ids.add(n.id); const soon = cache.get(W.id), news = soon !== S.P && !soon?.area ? soon : null, P = S.P = ids.size ? folded(W, ids) : W; if (news) news.fold = [...ids]; else cache.set(P.id, P); // News being arranged take the closed folders with them.
  clearInterval(walk); S.flow = S.sel = null; S.over = null; calm(); openCard(); draw(true); reveal(P.by.get(n.id)); remember(); const el = P.by.get(n.id).el; quietly = !key; el?.focus({preventScroll:true}); quietly = false; } // The camera stays where the person left it.

/* ---------- Input ---------- */
let drag = null; const hit = e => { const g = e.target.closest?.('.n'); return g ? S.P.by.get(g.dataset.id) : null; };
/* A folder answers over its whole area: a hull around its node and pages. The innermost folder wins. */
function hulls(P) { return P.nodes.filter(f => f.kind === 'folder' && f.x !== undefined).map(f => { const pts = []; for (const n of [f, ...f.files]) for (const u of [-1,1]) for (const v of [-n.hh, n.hh+n.foot]) pts.push([n.x+u*n.hw, n.y+v]);
  pts.sort((a,b) => a[0]-b[0] || a[1]-b[1]); const half = l => { const o = []; for (const p of l) { while (o.length > 1 && seg(o[o.length-2],o[o.length-1],p) <= 0) o.pop(); o.push(p); } o.pop(); return o; };
  let depth = 0; for (let p = f; p.parent; p = p.parent) depth++; return {f, depth, poly:[...half(pts), ...half(pts.slice().reverse())]}; }); }
const HULL = 14; function groupAt(x, y) { let top = null; for (const {f,depth,poly} of S.hulls) { let inside = true, d = 1e9; poly.forEach((a,i) => { const b = poly[(i+1)%poly.length], dx = b[0]-a[0], dy = b[1]-a[1], t = clamp(((x-a[0])*dx+(y-a[1])*dy)/(dx*dx+dy*dy||1),0,1); if (seg(a,b,[x,y]) < 0) inside = false; d = Math.min(d, Math.hypot(x-a[0]-dx*t, y-a[1]-dy*t)); });
    if (!inside && d > HULL) continue; const near = Math.min(...[f,...f.files].map(n => Math.hypot(x-n.x,y-n.y))), s = [inside ? 1 : 0, depth, -near]; if (!top || s[0] > top[0][0] || s[0] === top[0][0] && (s[1] > top[0][1] || s[1] === top[0][1] && s[2] > top[0][2])) top = [s,f]; } return top && top[1]; }
function target(e) { const n = hit(e); if (n) return n; const l = e.target.closest?.('.link'); if (l) return S.P.links[+l.dataset.l]; const r = map.getBoundingClientRect(), v = S.v; return groupAt((e.clientX-r.left-v.x)/v.k, (e.clientY-r.top-v.y)/v.k); }
let wait = 0, next = null, quiet = 0, zooming = false; // A short wait before every change, so crossing the map does not flash.
const settle = t => { clearTimeout(wait); next = t; if (S.hover !== t) { S.hover = t; paint(); } };
const hover = t => { S.tip = t && !t.pts ? t : null; if (t === next) { tipAt(); return; } next = t; clearTimeout(wait); if (t !== S.hover) wait = setTimeout(() => settle(t), t ? 60 : 120); tipAt(); };
const calm = () => { S.tip = null; settle(null); };
map.addEventListener('pointerdown', e => { if (e.button) return; drag = {x:e.clientX, y:e.clientY, n:hit(e), v:S.v}; cancelAnimationFrame(anim); S.to = null; map.setPointerCapture(e.pointerId); });
map.addEventListener('pointermove', e => { if (!drag) { if (!zooming) hover(target(e)); return; } const dx = e.clientX-drag.x, dy = e.clientY-drag.y; if (!drag.on && Math.hypot(dx,dy) < 4) return; if (!drag.on) calm(); drag.on = true; map.classList.add('drag'); view({k:S.v.k, x:drag.v.x+dx, y:drag.v.y+dy}); });
map.addEventListener('pointerup', () => { const d = drag; drag = null; map.classList.remove('drag'); if (d && !d.on) act(d.n); });
map.addEventListener('pointercancel', () => { drag = null; map.classList.remove('drag'); });
const errors = $('#errors'); errors.addEventListener('pointerenter', () => { if (S.P.errors) hover(ERRORS); }); errors.addEventListener('pointerleave', () => hover(null));
errors.addEventListener('focus', () => { if (errors.matches(':focus-visible')) hover(ERRORS); }); errors.addEventListener('blur', () => hover(null));
const failing = $('#failing'), shutErrors = () => { failing.hidden = true; errors.setAttribute('aria-expanded', false); };
errors.addEventListener('click', () => { const on = !S.pin; select(null); S.pin = on; failing.hidden = !on; errors.setAttribute('aria-expanded', on); paint(); });
failing.addEventListener('click', e => { const b = e.target.closest('button'), n = b && S.P.by.get(b.dataset.file); if (!n) return; for (let f = n.parent; f; f = f.parent) if (S.P.shut.has(f)) { act(f); break; } const m = S.P.by.get(n.id); if (m?.x !== undefined) { shutErrors(); select(m); } }); // A closed folder opens for the file inside it.
map.addEventListener('pointerleave', () => { if (!drag) hover(null); });
map.addEventListener('focusin', e => { if (!quietly && e.target.matches(':focus-visible')) hover(hit(e)); });
map.addEventListener('focusout', () => hover(null));
map.addEventListener('keydown', e => { const n = hit(e); if (!n) return; if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); return act(n, true); }
  const d = {ArrowLeft:[-1,0],ArrowRight:[1,0],ArrowUp:[0,-1],ArrowDown:[0,1]}[e.key]; if (!d) return; e.preventDefault(); let best = null; for (const m of S.live) if (m !== n && m.el) { const dx = m.x-n.x, dy = m.y-n.y, along = dx*d[0]+dy*d[1], side = Math.abs(dx*d[1])+Math.abs(dy*d[0]); if (along > 4 && side < along*2 && (!best || along+side*1.6 < best[0])) best = [along+side*1.6,m]; }
  if (best) { n.el.tabIndex = -1; best[1].el.tabIndex = 0; best[1].el.focus({preventScroll:true}); } });
map.addEventListener('wheel', e => { e.preventDefault(); if (!zooming) { zooming = true; calm(); } clearTimeout(quiet); quiet = setTimeout(() => { zooming = false; const under = document.elementFromPoint(e.clientX, e.clientY); if (under && map.contains(under)) hover(target({target:under, clientX:e.clientX, clientY:e.clientY})); }, 160); const r = map.getBoundingClientRect(); zoom(e.clientX-r.left, e.clientY-r.top, Math.exp(-clamp(e.deltaMode ? e.deltaY*16 : e.deltaY,-120,120)*(e.ctrlKey ? .01 : .0022))); }, {passive:false});
$('.zoom').addEventListener('click', e => { const z = e.target.closest('button')?.dataset.z, [w,h] = size(); if (D3 && z) return z === 'fit' ? D3.fit() : D3.zoom(z === 'in' ? 1.4 : 1/1.4); if (z === 'fit') go(whole()); else if (z) zoom(w/2,h/2,z === 'in' ? 1.4 : 1/1.4,true); });
q.addEventListener('input', () => { if (!S.P) return projects(); S.q = q.value; clearInterval(walk); S.flow = S.sel = null; S.pin = false; offer(); openCard(); paint(); remember(); });
const offers = $('#flows'); function offer() { const t = plain(q.value.trim()), L = S.P ? S.P.flows.filter(f => plain(f.name).includes(t)).slice(0,6) : []; offers.innerHTML = L.map(flowRow).join(''); offers.hidden = !L.length || document.activeElement !== q && !offers.contains(document.activeElement); }
q.addEventListener('focus', offer); q.addEventListener('blur', e => { if (!offers.contains(e.relatedTarget)) offers.hidden = true; });
offers.addEventListener('pointerdown', e => e.preventDefault()); offers.addEventListener('focusout', e => { if (e.relatedTarget !== q && !offers.contains(e.relatedTarget)) offers.hidden = true; });
offers.addEventListener('click', e => { const b = e.target.closest('[data-flow]'), f = b && S.P?.flows.find(x => x.name === b.dataset.flow); if (!f) return; offers.hidden = true; S.q = q.value = ''; openFlow(f); });
$('main').addEventListener('pointermove', e => { const r = $('main').getBoundingClientRect(); S.mouse = [e.clientX-r.left, e.clientY-r.top]; if (S.hover?.pts) tipAt(); }, true);
q.addEventListener('keydown', e => { if (e.key === 'ArrowDown' && !offers.hidden) { e.preventDefault(); return offers.querySelector('button').focus(); } if (e.key === 'Enter' && !S.P) { const R = wanted()[0]; if (R) location.hash = 'project/'+R.id; } else if (e.key === 'Enter') { const n = hits().find(n => n.kind !== 'folder'); if (n) act(n); else if (S.q.trim() && !offers.hidden) offers.querySelector('button').click(); } });
addEventListener('keydown', e => { if (e.key === '/' && !document.activeElement?.matches('input')) { e.preventDefault(); return q.focus(); } if (e.key === 'Escape' && !menu.hidden) { shutMenu(); return sift.focus(); } if (!S.P) { if (e.key === 'Escape' && q.value) { q.value = ''; projects(); } return; } if (e.key === 'Escape') { if (S.sel || S.pin || S.flow) select(null); else { S.q = q.value = ''; paint(); remember(); } } });

/* ---------- Theme: the one of the device until the person chooses. The app changes the window, and the page follows it ---------- */
const lamp = $('#theme'), lamps = () => { lamp.title = `Switch to ${dark() ? 'light' : 'dark'} mode`; lamp.setAttribute('aria-label', lamp.title); };
media.addEventListener('change', () => { defs(); lamps(); }); lamps();
lamp.addEventListener('click', () => send({cmd:'theme', on:!dark()}));

/* ---------- Routes ---------- */
function remember() { if (coming !== null) return; const p = new URLSearchParams(); if (S.sel) p.set('node',S.sel.id); if (S.q.trim()) p.set('q',S.q.trim()); try { history.replaceState(history.state,'',`#project/${S.P.id}${[...p].length ? '?'+p : ''}`); } catch {} }
const lately = R => R.used?.minutes ?? R.when, recent = () => SRC.map(s => load(s.id)).sort((a,b) => lately(a)-lately(b)); // Minutes since an agent used it, or since its last change.
/* The sidebar: its search and its filters decide what is listed there. Home always shows every project, in the same order, and has a search of its own. */
const sift = $('#sift'), menu = $('#menu'), F0 = {sort:'recent', errors:false}, ICON = {repo:'<circle cx="4.5" cy="3.5" r="1.6"/><circle cx="4.5" cy="12.5" r="1.6"/><circle cx="11.5" cy="5.5" r="1.6"/><path d="M4.5 5.1v5.8M11.5 7.1c0 2.6-7 1.4-7 3.8"/>', folder:'<rect x="3" y="3.2" width="10" height="7.2" rx="1.2"/><path d="M1.6 12.8h12.8"/>'}, PLACE = {repo:'Repository', folder:'Folder on this computer'};
try { Object.assign(F0, JSON.parse(localStorage.getItem('memorie-list'))); } catch {}
const ordered = L => F0.sort === 'name' ? L.sort((a,b) => a.name.localeCompare(b.name, 'en', {sensitivity:'base'})) : L;;
const preview = R => { ready(R); R = R.whole || R; const b = bounds(R), bw = Math.max(620, b[2]-b[0]+8); return `<svg aria-hidden="true" viewBox="${f1((b[0]+b[2])/2-bw/2)} ${f1(b[1]-4)} ${f1(bw)} ${f1(b[3]-b[1]+6)}" preserveAspectRatio="xMidYMid meet">${drawing(R,true).replace(/ (tabindex|role|aria-label|id|data-\w+)="[^"]*"/g,'')}</svg>`; };
let leave = null, shown0 = ''; const brief = window.MemorieHome.ago, quit = () => { if (typeof leave === 'function') leave(); leave = null; };
/* Two folders with the same start must not look the same, so a long place loses its beginning. */
const where = p => { if (!p || p.length <= 27) return p; const s = p.split(/[\\/]/), end = s.slice(-2).join('/'); return '\u2026/'+(end.length <= 25 ? end : s.at(-1)); };
const wanted = () => { const t = S.P ? '' : plain(q.value.trim()); return ordered(recent().filter(R => (!F0.errors || R.errors) && plain(R.name).includes(t))); };
function listed() { const L = wanted(), box = $('#list'), at = coming ?? S.P?.id, on = box.contains(document.activeElement) ? document.activeElement.getAttribute('href') : null;
  box.innerHTML = L.map(R => `<a class="item" href="#project/${esc(R.id)}" ${R.id === at ? 'aria-current="page"' : ''}><b>${esc(R.name)}</b><small><svg viewBox="0 0 16 16" aria-hidden="true">${ICON[R.kind] || ICON.folder}</svg><span${R.place ? ` title="${esc(R.place)}"` : ''}>${esc(where(R.place) || PLACE[R.kind] || PLACE.folder)}</span></small></a>`).join('') || '<p class="none">No projects found</p>';
  if (coming !== null) for (const a of [$('.home'), $('#open')]) a.removeAttribute('aria-current'); if (on) [...box.querySelectorAll('a')].find(a => a.getAttribute('href') === on)?.focus({preventScroll:true}); }
let composing = false; // Text being composed in Home's search would be lost by drawing Home again.
function projects() { listed(); const L = ordered(recent());
  sift.classList.toggle('used', F0.errors || F0.sort !== 'recent'); for (const b of menu.querySelectorAll('button')) b.setAttribute('aria-checked', b.dataset.sort ? b.dataset.sort === F0.sort : F0.errors);
  const el = $('#home'); if (S.P || greeting || el.hidden) return; const cards = L.map(R => ({id:R.id, name:R.name, kind:R.kind, errors:R.errors, when:R.when, size:R.sizes?.[''] || '', used:R.used || null, spent:R.spent ?? null, saved:R.saved ?? null, href:`#project/${R.id}`})), now = JSON.stringify(L.map(R => [R.id, R.mark, !!R.missing, R.place || '', R.errors, R.sizes?.[''] || '', R.used?.by || '', R.spent ?? null, R.saved ?? null]));
  if (leave && now === shown0) { for (const a of el.querySelectorAll('a')) { const t = a.querySelector('.hc-when'), R = t && L.find(R => a.getAttribute('href') === '#project/'+R.id); if (R) t.textContent = brief(lately(R)); } return; }
  if (leave && composing) return; const field = el.querySelector('input'), typed = field && {value:field.value, here:field === document.activeElement, caret:[field.selectionStart, field.selectionEnd, field.selectionDirection]};
  const top = $('main').scrollTop, on = el.contains(document.activeElement) ? document.activeElement.getAttribute('href') : null; quit(); el.innerHTML = ''; shown0 = now; el.className = 'mounted';
  leave = window.MemorieHome.mount(el, cards, {flat:id => preview(load(id))}); const input = typed && el.querySelector('input'); if (input) { if (typed.value !== input.value) { input.value = typed.value; input.dispatchEvent(new Event('input', {bubbles:true})); } if (typed.here) { input.focus({preventScroll:true}); input.setSelectionRange(...typed.caret); } } $('main').scrollTop = top; if (on) [...el.querySelectorAll('a')].find(a => a.getAttribute('href') === on)?.focus({preventScroll:true}); }
$('#home').addEventListener('compositionstart', () => { composing = true; }); $('#home').addEventListener('compositionend', () => { composing = false; setTimeout(projects); });
const shutMenu = () => { menu.hidden = true; sift.setAttribute('aria-expanded', false); };
sift.addEventListener('click', () => { menu.hidden = !menu.hidden; sift.setAttribute('aria-expanded', !menu.hidden); if (!menu.hidden && sift.matches(':focus-visible')) menu.querySelector('button').focus(); });
menu.addEventListener('click', e => { const b = e.target.closest('button'); if (!b) return; if (b.dataset.sort) F0.sort = b.dataset.sort; else F0.errors = !F0.errors; try { localStorage.setItem('memorie-list', JSON.stringify(F0)); } catch {} projects(); });
menu.addEventListener('keydown', e => { const d = {ArrowDown:1, ArrowUp:-1}[e.key], l = [...menu.querySelectorAll('button')]; if (d) { e.preventDefault(); l[(l.indexOf(document.activeElement)+d+l.length)%l.length].focus(); } });
addEventListener('pointerdown', e => { if (!menu.hidden && !e.target.closest('#menu,#sift')) shutMenu(); });
/* Welcome: what Home shows while there are no projects. #welcome shows it again at any time and changes nothing. */
const start = $('#start'); let greeting = null; const LOGO = {claude:'claude', codex:'agents', cursor:'cursor', vscode:'copilot', 'copilot-cli':'copilot', gemini:'gemini', opencode:'opencode', zed:'zed', windsurf:'windsurf', cline:'cline', qwen:'qwen', warp:'warp'}, found = () => (window.MEMORIE_AGENTS || []).filter(a => a && a.id && a.name);
function part() { const g = greeting; greeting = copied = fresh = null; $('#open').removeAttribute('aria-current'); if (g) { clearTimeout(g.late); try { g.view?.destroy(); } catch {} } start.replaceChildren(); start.className = ''; start.hidden = true; }
function chrome(on) { $('.side').classList.toggle('empty', !on); $('#open').hidden = !on; linked(); q.disabled = sift.disabled = !on; }
/* Connecting an agent: pick it by its logo and copy the text, by itself or as a server for every project. Welcome shows it, and so does the sidebar. */
let copied = null, fresh = null; const SHOWN = 5, ANYONE = '<svg class="logo" viewBox="0 0 24 24" aria-hidden="true"><path d="M9 3v5M15 3v5M6.500 8h11v3.500a5.500 5.500 0 0 1-11 0ZM12 17v4"/></svg>';
const face = a => a.id === 'other' ? ANYONE : ICONS[LOGO[a.id]] ? `<svg class="logo" aria-hidden="true"><use href="#i-${LOGO[a.id]}" width="100%" height="100%"/></svg>` : `<b class="cn-letter" aria-hidden="true">${esc(a.name[0])}</b>`;
/* The state of the agents, always from what is really installed: the app checks it while its window is open. */
const joined = () => (window.MEMORIE_CONNECT?.agents || []).filter(a => a && a.installed), PLUS = '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 3v10M3 8h10"/></svg>';
function linked() { const L = joined(), b = $('#open'), used = SRC.map(s => s.used).filter(Boolean).sort((x,y) => x.minutes-y.minutes)[0]; b.classList.toggle('linked', !!L.length); const html = L.length ? `<i class="live" aria-hidden="true"></i><span>${esc(L[0].name)}${L.length > 1 ? ` +${L.length-1}` : ''} connected<small>${used ? `Last used ${ago(used.minutes)}` : 'Not used yet'}</small></span>` : `${PLUS}Connect an agent`; if (b.innerHTML !== html) b.innerHTML = html; b.title = L.map(a => a.name).join(', '); }
const agentsToConnect = () => (window.MEMORIE_CONNECT?.agents || []).filter(a => a && a.id && a.name && (a.auto || a.manual?.text));
function connecting() { let all = agentsToConnect(); const had = new Set(all.filter(a => a.installed).map(a => a.id)), el = document.createElement('div'); el.className = 'cn'; let mode = 'auto', at = all[0], marks = new Set(), row = all.filter(a => ICONS[LOGO[a.id]] && !marks.has(LOGO[a.id]) && marks.add(LOGO[a.id])).slice(0,SHOWN), back = 0;
  el.innerHTML = `<section class="cn-card" aria-labelledby="cn-title"><div class="cn-say"><h2 id="cn-title">Connect your agent</h2><p></p></div><div class="cn-box"><div class="cn-bar"><div class="cn-tabs" role="tablist" aria-label="How to connect"><button type="button" role="tab" id="cn-auto" aria-controls="cn-text" data-mode="auto">Automatic</button><button type="button" role="tab" id="cn-manual" aria-controls="cn-text" data-mode="manual">Manual</button></div><div class="cn-pick"><div class="cn-logos" role="radiogroup" aria-label="Your agent"></div><button type="button" class="cn-more" aria-label="Other agents" data-tip="Other agents" aria-haspopup="menu" aria-expanded="false"><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3 8h10M9 4l4 4-4 4"/></svg></button><button type="button" class="cn-copy">Copy</button><div class="cn-list" role="menu" aria-label="Other agents" hidden></div></div></div><pre class="cn-text" id="cn-text" role="tabpanel" tabindex="0"></pre></div></section><p class="cn-state" role="status"></p>`;
  const $$ = s => el.querySelector(s), box = $$('.cn-text'), button = $$('.cn-copy'), state = $$('.cn-state'), more = $$('.cn-more'), list = $$('.cn-list'), WAIT = 'Waiting for your agent', dress = () => { el.classList.toggle('done', !!at?.installed); $$('h2').innerHTML = at?.installed ? `<i class="live" aria-hidden="true"></i>${esc(at.name)} is connected` : `Connect ${at && at.id !== 'other' ? esc(at.name) : 'your agent'}`; }, way = () => at?.auto ? mode : 'manual', text = () => (way() === 'auto' ? at?.auto : at?.manual?.text) || ''; // Some agents can only be set up by hand.
  const say = () => { if (at?.installed) return 'It uses Memorie by itself in every project. There is nothing else to do.'; if (way() === 'auto') return 'Copy the line and paste it into your agent.'; const who = at?.id === 'other' ? 'Your agent' : esc(at?.name || 'Your agent'); return `${at?.manual?.kind === 'command' ? 'Paste this once in a terminal.' : `Add this once to ${at?.manual?.file ? `<span class="cn-file">${esc(at.manual.file)}</span>` : 'the MCP settings of your agent'}.`} ${who} then uses Memorie in every project.`; };
  // Any other agent has no state of its own, so it tells which ones became ready while the card was open.
  const status = () => { const ready = at?.installed ? at : at?.id === 'other' && all.find(a => a.installed && !had.has(a.id)); return at?.installed ? '' : ready ? `${ready.name} is connected` : WAIT; };
  const show = () => { clearTimeout(back); dress(); $$('.cn-say p').innerHTML = say(); box.textContent = text(); box.scrollTop = 0; box.setAttribute('aria-labelledby', 'cn-'+way()); button.textContent = 'Copy'; button.disabled = !text(); state.textContent = status();
    $$('.cn-logos').innerHTML = row.map(a => `<button type="button" role="radio" data-agent="${esc(a.id)}" aria-label="${esc(a.name)}" data-tip="${esc(a.name)}" aria-checked="${a === at}" tabindex="${a === at ? 0 : -1}">${face(a)}</button>`).join('');
    for (const b of el.querySelectorAll('[data-mode]')) { const on = b.dataset.mode === way(); b.disabled = b.dataset.mode === 'auto' && !at?.auto; b.setAttribute('aria-selected', on); b.tabIndex = on ? 0 : -1; } };
  const choose = (id, focus) => { at = all.find(a => a.id === id) || at; if (!row.includes(at)) row = [...row.slice(0,SHOWN-1), at]; show(); if (focus) $$('.cn-logos [aria-checked=true]').focus(); };
  const shut = focus => { if (list.hidden) return; list.hidden = true; more.setAttribute('aria-expanded', false); if (focus) more.focus(); };
  const open = () => { list.innerHTML = all.filter(a => !row.includes(a)).map(a => `<button type="button" role="menuitem" data-agent="${esc(a.id)}">${face(a)}<span>${esc(a.name)}</span></button>`).join(''); list.hidden = false; more.setAttribute('aria-expanded', true); list.style.maxHeight = Math.max(120, innerHeight-more.getBoundingClientRect().bottom-22)+'px'; list.querySelector('button')?.focus({preventScroll:true}); };
  el.addEventListener('click', e => { const b = e.target.closest('button'); if (!b) return shut(); if (b === button) { shut(); return send({cmd:'copy', agent:at.id, mode:way()}); } if (b === more) return list.hidden ? open() : shut(true); if (b.dataset.mode) { mode = b.dataset.mode; shut(); return show(); } const inside = list.contains(b); shut(); choose(b.dataset.agent, inside || e.detail === 0); });
  el.addEventListener('focusout', e => { if (!list.hidden && e.relatedTarget && !$$('.cn-pick').contains(e.relatedTarget)) shut(); });
  el.addEventListener('pointerdown', e => { if (!e.target.closest('.cn-list,.cn-more')) shut(); });
  el.addEventListener('keydown', e => { if (e.key === 'Escape' && !list.hidden) { e.preventDefault(); e.stopPropagation(); return shut(true); } const group = e.target.closest('.cn-logos,.cn-tabs,.cn-list'), l = group && [...group.querySelectorAll('button')], i = l ? l.indexOf(e.target) : -1; if (i < 0) return;
    const n = {ArrowRight:i+1, ArrowDown:group === list ? i+2 : i+1, ArrowLeft:i-1, ArrowUp:group === list ? i-2 : i-1, Home:0, End:l.length-1}[e.key]; if (n === undefined) return; e.preventDefault(); const to = l[group === list ? Math.max(0,Math.min(l.length-1,n)) : (n+l.length)%l.length];
    if (group === list) return to.focus(); if (to.disabled) return; if (to.dataset.mode) { mode = to.dataset.mode; show(); return to.focus(); } choose(to.dataset.agent, true); });
  copied = (id, how, ok) => { if (id !== at?.id || how !== way()) return; clearTimeout(back); if (ok) { button.textContent = 'Copied'; state.textContent = status(); back = setTimeout(() => { button.textContent = 'Copy'; }, 2000); } else { getSelection().selectAllChildren(box); state.textContent = 'Copy the selected text yourself'; } };
  fresh = () => { const now = agentsToConnect(), same = a => now.find(b => b.id === a.id); if (!now.length) return; all = now; at = at && same(at) || now[0]; row = row.map(same).filter(Boolean); if (box.textContent !== text()) box.textContent = text(); button.disabled = !text(); if (state.textContent !== status()) state.textContent = status(); dress(); $$('.cn-say p').innerHTML = say(); };
  show(); return el; }
window.memorieCopied = (agent, mode, ok) => { window.MemorieRest.news(); if (greeting) copied?.(agent, mode, !!ok); };
window.memorieConnect = data => { if (!Array.isArray(data?.agents)) return; window.MEMORIE_CONNECT = data; linked(); if (greeting) fresh?.(); };
function welcome() { part(); quit(); $('#home').innerHTML = ''; $('#home').hidden = true; start.hidden = false; shown0 = ''; chrome(!!SRC.length); q.value = ''; $('#open').toggleAttribute('aria-current', !!SRC.length); $('.home').toggleAttribute('aria-current', !SRC.length); if (SRC.length) projects(); else { $('#list').innerHTML = ''; sift.classList.remove('used'); }
  const g = greeting = {view:null, open:false, ids:new Set(SRC.map(s => s.id))}, title = joined().length ? 'Memorie is on' : 'Welcome to Memorie';
  try { g.view = window.MemorieWelcome?.mount(start, {title, panel:connecting()}) || null; } catch { g.view = null; start.replaceChildren(); }
  if (!g.view) { start.className = 'plain'; start.innerHTML = `<h1>${title}</h1>`; start.append(connecting()); } }
function opened(id) { // A project joined: Welcome leaves and shows it. Several at once show Home.
  const g = greeting; if (!g || g.open || !SRC.length || coming !== null) return; g.open = true; const added = SRC.filter(s => !g.ids.has(s.id)), one = added.length === 1 ? added[0].id : !added.length && SRC.some(s => s.id === id) ? id : null, to = one ? `#project/${one}` : '#home', keys = !!start.querySelector(':focus-visible'); let done = false;
  const go = () => { if (done || greeting !== g || coming !== null) return; done = true; if (location.hash !== to) swap(to); arrive(); route(); if (keys) $(one ? '#list [aria-current]' : '#home a')?.focus({preventScroll:true}); };
  const part = () => { if (greeting !== g || coming !== null) return; if (!SRC.length || one && !load(one)) { g.open = false; return opened(); } if (!g.view) return go(); g.late = setTimeout(go, 4000); try { g.view.leave(go); } catch { go(); } };
  one ? until(one, () => greeting === g && coming === null).then(part) : part(); } // Welcome stays until the map that follows it is ready.
const swap = url => { try { history.replaceState(history.state, '', url); } catch {} };
let landed = 0; function arrive() { document.body.classList.add('arrive'); clearTimeout(landed); landed = setTimeout(() => document.body.classList.remove('arrive'), 900); }

/* Back and forward: every visited page carries its place in the history, so the arrows know where the ends are. */
let here = -1, last = -1; try { last = +(sessionStorage.getItem('memorie-last') ?? -1); } catch {}
function visited() { const i = history.state?.i; if (i === undefined) { last = ++here; try { history.replaceState({i:here}, '', location.hash || '#home'); } catch {} } else { here = i; last = Math.max(last, i); } try { sessionStorage.setItem('memorie-last', last); } catch {} $('#back').disabled = here <= 0; $('#next').disabled = here >= last; }
$('#back').addEventListener('click', () => history.back()); $('#next').addEventListener('click', () => history.forward());
function draw(keep, other) { const P = S.P; drag = null; map.classList.remove('drag'); world.innerHTML = drawing(P); S.live = shown(P); const el = new Map([...world.querySelectorAll('.n')].map(g => [g.dataset.id, g])); const tags = new Map([...world.querySelectorAll('.nm')].map(g => [g.dataset.n, g])); for (const n of P.nodes) { n.el = el.get(n.id) || null; if (n.el && n.kind === 'file') n.nm = tags.get(n.id); } S.els = {links:[...world.querySelectorAll('.link')], limbs:[...world.querySelectorAll('.limb')], twigs:[...world.querySelectorAll('.twig')], stems:[...world.querySelectorAll('.stems g')].map(g => [g, P.by.get(g.dataset.s)])}; S.hulls = hulls(P); nameAt = 0; const first = S.live.find(n => n.kind === 'folder' && n.el) || S.live.find(n => n.el); if (first) first.el.tabIndex = 0; S.k0 = fit().k; nameK = 0; mount3(keep, other); paint(); }
/* The page on screen stays, whole and usable, until the next one is ready to be shown. News may replace a project
   while it is prepared, so it is looked up again after every wait. */
async function until(id, wanted, turn) { for (;;) { const P = load(id); if (!P || P.area || !wanted()) return P; await prepare(P, turn); } }
function route() { visited(); shutMenu(); shutForget(); offers.hidden = true; const mine = ++going, id = location.hash.slice(1).split('?')[0], key = id.startsWith('project/') ? id.slice(8) : null, P = key === null ? null : load(key); coming = null; for (const R of cache.values()) if (R.job) R.job.turn = 5;
  if (key !== null && !P && SRC.length) swap('#home'); if (!P || P.area) return show();
  coming = key; if (!S.P && $('#home').hidden && start.hidden) { chrome(true); $('#wait').textContent = `Arranging ${P.name}`; $('#wait').hidden = false; } listed();
  until(key, () => mine === going).then(R => { if (mine !== going) return; coming = null; if (!R) swap('#home'); show(); }); }
function show() { $('#wait').hidden = true; composing = false; clearInterval(walk); S.flow = S.over = null; const was = S.P;
  const [id, query] = location.hash.slice(1).split('?'), p = Object.fromEntries(new URLSearchParams(query||'')), P = id.startsWith('project/') ? sheet(id.slice(8)) : null;
  const fresh = !P && (!SRC.length || id === 'welcome'); if (!fresh) { part(); chrome(true); }
  $('#home').hidden = !!P; $('#project').hidden = !P; document.title = P ? `${P.name}, Memorie` : 'Memorie';
  if (!P || !was) unmount3(); if (P) { quit(); $('#home').innerHTML = ''; } P ? $('.home').removeAttribute('aria-current') : $('.home').setAttribute('aria-current','page'); q.setAttribute('aria-label', P ? 'Search this project' : 'Search projects');
  S.pin = false; S.sel = S.hover = S.tip = next = null; clearTimeout(wait); S.P = P; cancelAnimationFrame(anim); S.to = null;
  bar();
  if (!P) { S.q = ''; if (was !== null) q.value = ''; $('#hits').textContent = ''; return fresh ? welcome() : projects(); }
  S.q = q.value = p.q||''; projects(); draw(!!was, was !== P); view(whole()); const n = P.by.get(p.node); if (n?.x !== undefined && n.kind !== 'folder') select(n); else openCard();
}
addEventListener('hashchange', route); addEventListener('resize', () => { if (S.P) { S.k0 = fit().k; nameK = 0; const v = atRest() ? whole() : S.to || S.v; cancelAnimationFrame(anim); S.to = null; view(v); } });

/* ---------- What the project offers ---------- */
const tools = $('#tools');
const forgetButton = $('#forget'), sure = $('#sure');
/* What this project saved, in the words and the colours of Home. What was spent waits behind it. */
const gain = $('#gain'), shutGain = () => gain.setAttribute('aria-expanded', false);
function spared({spent, saved}) { const {tokens, percent} = window.MemorieHome, known = Number.isFinite(spent) && Number.isFinite(saved) && spent > 0, cut = known ? percent(spent, saved) : ''; gain.hidden = !known; if (!known) return shutGain();
  gain.innerHTML = cut ? `<b>${tokens(saved)} saved</b> <span>${cut}, estimated</span>` : 'No savings yet'; $('#spend .part').style.width = cut ? saved/(spent+saved)*100+'%' : 0; $('#spend .part').hidden = !cut;
  $('#spend b').textContent = `${tokens(spent)} tokens spent`; $('#spend span').textContent = cut ? `Memorie saved an estimated ${cut} of all tokens, cached ones included.` : 'All tokens count, cached ones included.'; }
gain.addEventListener('click', () => gain.setAttribute('aria-expanded', gain.getAttribute('aria-expanded') !== 'true')); gain.addEventListener('blur', shutGain); gain.addEventListener('keydown', e => { if (e.key === 'Escape' && gain.getAttribute('aria-expanded') === 'true') { e.stopPropagation(); shutGain(); } });
function bar() { const P = S.P; if (!P) return; const n = P.errors, weight = P.sizes?.[''] || ''; $('#weight').textContent = weight; $('#weight').hidden = !weight; spared(P); errors.innerHTML = errorText(n)+(n ? '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="m4.5 6.500 3.500 3.500 3.500-3.500"/></svg>' : ''); errors.disabled = !n; errors.classList.toggle('red', !!n); $('#facts').hidden = P.bare && !n; $('#blank').hidden = !P.bare || shown(P).length > 1;
  $('#gone').hidden = !P.missing; $('#gone').title = P.place || ''; tools.hidden = false;
  failing.innerHTML = (P.failing || []).map(e => { const tag = e.path && P.by.get(e.path) ? 'button' : 'div'; return `<${tag} class="fault" ${tag === 'button' ? 'type="button" ' : ''}data-file="${esc(e.path || '')}"><b>${esc(e.path ? e.path+(e.line ? ':'+e.line : '') : e.command)}</b><span>${esc(e.message)}</span></${tag}>`; }).join(''); /* Only what is on the map can be pressed. */ if (!n) { if (!failing.hidden) S.pin = false; shutErrors(); } }
const shutForget = () => { sure.hidden = true; forgetButton.setAttribute('aria-expanded', false); };
forgetButton.addEventListener('click', () => { const open = sure.hidden; shutForget(); if (!open) return; $('#sure b').textContent = `Forget ${S.P.name}?`; sure.hidden = false; forgetButton.setAttribute('aria-expanded', true); $('#keep').focus({preventScroll:true}); });
$('#keep').addEventListener('click', () => { shutForget(); forgetButton.focus(); }); $('#yes').addEventListener('click', () => { send({cmd:'forget', project:S.P.id}); shutForget(); });
sure.addEventListener('keydown', e => { if (e.key === 'Escape') { e.stopPropagation(); shutForget(); forgetButton.focus(); } });
/* What happened to a file, once: it goes with a click or after eight seconds in view, and does not come back. */
const notice = $('#notice'), told = new Set(), queue = []; let telling = null, viewed = 0, tock = 0;
function tell() { clearInterval(tock); telling = queue.shift() || null; notice.hidden = !telling; if (!telling) return; const {kind, paths = [], text} = telling, name = String(paths[0] || '').split('/').pop(), more = paths.length-1;
  notice.querySelector('span').textContent = text || `${name} ${{removed:'left the map', moved:'moved', restored:'is back'}[kind] || 'changed'}`; notice.querySelector('b').textContent = !text && more > 0 ? `+${more}` : ''; notice.title = paths.slice(0,12).join('\n'); viewed = 0; let was = performance.now();
  tock = setInterval(() => { const now = performance.now(); if (!document.hidden) viewed += Math.min(now-was, 500); was = now; if (viewed >= 8000 && !notice.matches(':hover,:focus-visible')) dismiss(); }, 250); }
function dismiss() { if (!telling) return; send({cmd:'notice_seen', id:telling.id}); tell(); }
notice.addEventListener('click', dismiss);
window.memorieNotice = n => { if (!n) return; if (told.has(n.id)) { const i = queue.findIndex(q => q.id === n.id); if (i >= 0) queue[i] = n; else if (telling?.id === n.id) { queue.unshift(n); tell(); } return; } told.add(n.id); queue.push(n); window.MemorieRest.news(); if (!telling) tell(); };
/* The sidebar opens and closes with its button or with Command B (Control B elsewhere). */
function fold(shut) { document.body.classList.toggle('folded', shut); $('.side').inert = shut; $('#unfold').hidden = !shut; try { localStorage.setItem('memorie-side', shut ? 'closed' : 'open'); } catch {} dispatchEvent(new Event('resize')); }
$('#fold').addEventListener('click', () => { fold(true); $('#unfold').focus({preventScroll:true}); }); $('#unfold').addEventListener('click', () => { fold(false); $('#fold').focus({preventScroll:true}); });
addEventListener('keydown', e => { if ((e.metaKey || e.ctrlKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === 'b') { e.preventDefault(); fold(!document.body.classList.contains('folded')); } });
$('#open').addEventListener('click', () => { location.hash = 'welcome'; });
const say = $('#say'); let hush = 0, updated = false; /* Twelve seconds in view, or until it is pressed. */
function message(text) { clearInterval(hush); say.classList.toggle('stays', !text && updated); say.hidden = !text && !updated; if (!text && updated) return void (say.innerHTML = 'Memorie was updated<button type="button" class="again">Restart</button><button type="button" aria-label="Close"><svg viewBox="0 0 16 16" aria-hidden="true"><path d="m4.5 4.5 7 7M11.5 4.5l-7 7"/></svg></button>'); say.textContent = text || ''; let left = 48; if (text) hush = setInterval(() => { if (!document.hidden && !say.matches(':hover') && !--left) message(''); }, 250); }
window.memorieUpdated = () => { updated = true; if (say.hidden) message(''); }; // The offer stays until it is taken or closed; a message only covers it for a while.
say.addEventListener('click', e => { const b = e.target.closest('button'); if (say.classList.contains('stays')) { if (!b) return; if (b.matches('.again')) return send({cmd:'restart'}); updated = false; } message(''); });

/* ---------- Live updates from the app ---------- */
let pressed = false, later = null; addEventListener('pointerdown', () => { pressed = true; }, true); for (const t of ['pointerup','pointercancel','blur']) addEventListener(t, () => { pressed = false; if (later) { const l = later; later = null; setTimeout(() => window.memorieUpdate(l)); } }, true);
function next3(P, src) { // The same project with news: whatever is still there keeps its place.
  const W = P.whole || P, Q = parse(src); Q.fold = P.shut.size ? [...P.shut].map(f => f.id) : P.fold; if (W.area) Q.fixed = {area:W.area, at:new Map(W.nodes.filter(n => n.x !== undefined).map(n => [n.id, [n.x,n.y]]))}; else Q.fixed = P.fixed; return Q; }
const renew = (P, src) => { const fresh = new Map(FORMAT.read(src.raw).files.map(f => [f.path, f.when])); for (const n of P.nodes) if (fresh.has(n.id)) n.when = fresh.get(n.id); for (const k of ['kind','missing','sizes','used','spent','saved']) P[k] = src[k]; P.place = src.root; if (fresh.size) P.when = Math.min(...fresh.values()); };
function update(list) { window.MemorieRest.news(); SRC = window.MEMORIE = list; const had = S.P; ahead();
  for (const [id,P] of [...cache]) { const src = list.find(s => s.id === id); if (!src) { stop(P); cache.delete(id); continue; }
    if (FORMAT.mark(src) !== P.mark) { stop(P); cache.set(id, next3(P, src)); continue; }
    renew(P, src); if (P.whole) renew(P.whole, src); }
  if (coming !== null) { if (!list.some(s => s.id === coming)) { swap('#home'); return route(); } linked(); if (greeting || !had || !load(had.id)) return projects(); } // What is on screen stays, even if its project is gone, until the next page is ready.
  if (greeting && (location.hash !== '#welcome' || list.some(s => !greeting.ids.has(s.id)))) return opened();
  if (greeting) return list.length ? projects() : welcome(); if (!list.length) { swap('#home'); return route(); }
  if (!had) { linked(); return projects(); } const Q = load(had.id); if (!Q) { swap('#home'); return route(); }
  if (Q.area) return renewed(); // Arranging the news of a real project can take seconds: what is on screen stays usable, and news that arrive meanwhile wait for their turn.
  const here = () => S.P?.id === had.id; arranging = true; linked(); projects();
  until(had.id, here, coming === null ? 12 : 40).then(() => { if (here()) renewed(); }).finally(() => { arranging = false; if (later && !pressed) { const l = later; later = null; window.memorieUpdate(l); } }); }
let arranging = false; function renewed() { const had = S.P, P = sheet(had.id); if (!P) return;
  if (P !== had) { const same = n => n && n.id ? P.by.get(n.id) || null : null, live = n => n && n.x !== undefined ? n : null, sel = live(same(S.sel)), flow = S.flow && P.flows.find(f => f.name === S.flow.name), over = S.hover === ERRORS ? ERRORS : live(same(S.hover)); const said = n => n.about?.purpose, keyOf = l => l.a.id+'>'+l.b.id+'|'+(l.e?.why || ''), old = new Set((had.links || []).map(keyOf));
    S.news = {ids:new Set(shown(P).filter(n => { const m = had.by.get(n.id); return !m || said(n) && said(n) !== said(m); }).map(n => n.id)), ties:new Set(P.links.filter(l => !old.has(keyOf(l))).map(l => l.a.id+'>'+l.b.id)), gone:shown(had).filter(n => !P.by.has(n.id) && (!n.marked || n.first))};
    S.P = P; S.sel = sel; S.hover = next = over; S.tip = live(same(S.tip)); S.over = null; S.flow = flow || null; clearTimeout(wait); const v = S.v; draw(true); S.news = null; view(v); if (flow) { clearInterval(walk); openFlow(flow); } else openCard(); place(); }
  else if (S.sel) openCard();
  bar(); linked(); projects(); }
window.memorieUpdate = list => { if (!Array.isArray(list)) return; if (pressed || arranging) later = list; else update(list); };
window.memorieOpened = id => { window.MemorieRest.news(); if (greeting) opened(id); };
window.memorieMessage = text => { message(String(text || '')); const b = card.querySelector('.done:disabled'); if (b) b.disabled = false; }; // What was asked for may have failed: it can be tried again.
addEventListener('dragover', e => e.preventDefault()); addEventListener('drop', e => e.preventDefault());

document.addEventListener('memorierest', () => { if (D3 && (S.sel || S.tip) && !window.MemorieRest.still) { cancelAnimationFrame(follow); chase(); } });
defs(); try { if (localStorage.getItem('memorie-side') === 'closed') fold(true); } catch {} route();
/* The maps nobody opened yet are arranged while the computer has nothing else to do. */
let early = true; async function ahead() { if (early) return; early = true; try { for (;;) { while (coming !== null) await new Promise(r => setTimeout(r, 200)); const P = recent().find(P => !P.area); if (!P) break; await prepare(P, 5); } } finally { early = false; } } setTimeout(() => { early = false; ahead(); }, 400);
send({cmd:'connecting', on:true}); send({cmd:'ready'});
})();
