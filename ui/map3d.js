/* The full project map in true depth. The approved arrangement is kept as seen from the front; every folder
   group sits at its own depth. Each node is drawn once with canvas 2D into a large atlas, then instanced. */
(() => {
'use strict';
const NODE_V = `#version 300 es
precision highp float;
layout(location=0) in vec2 q; layout(location=1) in vec4 P; layout(location=2) in vec4 S; layout(location=3) in vec4 A;
uniform mat3 uR; uniform vec3 uEye,uX,uY; uniform vec2 uF; out vec2 vU; flat out vec4 vA;
void main(){ vec3 v=uR*(P.xyz-uEye)+uX*q.x*S.z*P.w+uY*q.y*S.w*P.w;
  gl_Position=vec4(v.xy*uF,0.,max(-v.z,1.)); if(-v.z<20.) gl_Position=vec4(2.,2.,0.,1.);
  vU=S.xy+(q*vec2(.5,-.5)+.5)*A.zw; vA=A; }`;
/* A.x: brightness, or below zero a plain silhouette; A.y: opacity */
const NODE_F = `#version 300 es
precision highp float; in vec2 vU; flat in vec4 vA; uniform sampler2D uTex; uniform vec3 uBg,uSide,uInk; out vec4 o;
void main(){ vec4 t=texture(uTex,vU,-.6);
  if(vA.x<0.){ float a=smoothstep(.72,.96,t.a)*vA.y; o=vec4((vA.x<-1.5?uInk:mix(uBg,uSide,-vA.x))*a,a); }
  else o=vec4(mix(uBg*t.a,t.rgb,vA.x),t.a)*vA.y; }`;
const LINE_V = `#version 300 es
precision highp float;
layout(location=0) in vec2 q; layout(location=1) in vec3 a; layout(location=2) in vec3 b; layout(location=3) in vec3 c; layout(location=4) in vec3 d; layout(location=5) in vec3 w;
uniform mat3 uR; uniform vec3 uEye; uniform vec2 uF,uRes; uniform float uPx; out float s; flat out float h; flat out vec2 k;
vec3 at(float t){ float u=1.-t; return uR*(u*u*u*a+3.*u*u*t*b+3.*u*t*t*c+t*t*t*d-uEye); }
void main(){ vec3 p=at(q.y),e=at(min(q.y+.02,1.)),f=at(max(q.y-.02,0.)); float z=max(-p.z,20.);
  vec2 n=(e.xy/max(-e.z,20.)-f.xy/max(-f.z,20.))*uF*uRes; n=normalize(n+1e-6); n=vec2(-n.y,n.x);
  float px=max(w.x*uF.y*uRes.y*.5/z,uPx*.9); h=px*.5+.5; s=q.x*(h+.5); k=w.yz;
  gl_Position=vec4(p.xy*uF/z+n*s*2./uRes,0.,1.); }`;
const LINE_F = `#version 300 es
precision highp float; in float s; flat in float h; flat in vec2 k; uniform vec3 uLo,uHi; out vec4 o;
void main(){ float a=clamp(h-abs(s),0.,1.)*k.y, r=s/h; vec3 c=mix(uLo,uHi,k.x)*(1.08-.3*r*r); o=vec4(c*a,a); }`;

const THEME = {
  dark: {bg:'#101214', page:'#2b2e31', top:'#34383b', edge:'#63686c', fold:'#4b5054', size:'#dfe2e4', name:'#eef0f1', dir:'#74797d', dir2:'#5a5f63', root:'#f4f5f5', rootInk:'#14171a', note:'#3f4448', noteInk:'#eceeef', err:'#ff7b6e', errInk:'#2b0b08', side:'#0a0b0c', lo:'#5b6165', hi:'#f0f2f3', ink:'#ffffff', cast:'rgba(0,0,0,.5)'},
  light:{bg:'#ffffff', page:'#ffffff', top:'#ffffff', edge:'#b4b9bd', fold:'#e2e5e7', size:'#43484c', name:'#1a1d1f', dir:'#6b7378', dir2:'#565d62', root:'#16191b', rootInk:'#ffffff', note:'#f4f5f6', noteInk:'#24282b', err:'#cf3226', errInk:'#ffffff', side:'#a3a9ad', lo:'#bcc1c5', hi:'#33393d', ink:'#16191b', cast:'rgba(20,28,34,.22)'}};
const rgb = h => [1,3,5].map(i => parseInt(h.slice(i,i+2),16)/255), clamp = (v,a,b) => Math.max(a,Math.min(b,v));
const seed = s => { let h = 2166136261; for (const c of String(s)) h = Math.imul(h^c.charCodeAt(0),16777619); h = Math.imul(h^h>>>15,2246822507); return ((h^h>>>13)>>>0)/4294967296; };
const FONT = '-apple-system,BlinkMacSystemFont,"Segoe UI",system-ui,sans-serif', FOV = .56, TAN = Math.tan(FOV/2), PAD = 11;

const BENDS = new Map(), STEPS = Array.from({length:28}, (_,i) => { const t = i/28, u = 1-t; return [u*u*u, 3*u*u*t, 3*u*t*t, t*t*t]; });
/* Every new version of a map used to ask for a context of its own. One that is done keeps its programs and waits here for the next. */
const SPARE = []; const spare = () => { let s; while ((s = SPARE.pop())) if (!s.gl.isContextLost()) return s; return null; };
function mount(host, scene, on = {}, from = null) {
  const had = spare(), canvas = had?.canvas || document.createElement('canvas'), gl = had?.gl || canvas.getContext('webgl2', {alpha:true, antialias:false, depth:false, powerPreference:'high-performance'});
  if (!gl) return null;
  const wrap = document.createElement('div'), back = document.createElement('div');
  wrap.style.cssText = 'position:absolute;inset:0;overflow:hidden;touch-action:none;user-select:none;-webkit-user-select:none;cursor:grab';
  back.style.cssText = 'position:absolute;left:0;top:0;width:42%;height:42%;transform:scale(2.38096);transform-origin:0 0;pointer-events:none';
  canvas.style.cssText = 'position:absolute;inset:0;width:100%;height:100%;pointer-events:none';
  canvas.setAttribute('aria-hidden','true'); wrap.append(back, canvas); host.append(wrap);
  const air = window.MemorieAir?.mount(back, scene.id), calm = matchMedia('(prefers-reduced-motion: reduce)'), scheme = matchMedia('(prefers-color-scheme: dark)');

  /* ---- scene ---- */
  scene = {...scene, nodes:scene.nodes.map(n => ({...n})), whole:scene.whole?.map(n => ({...n}))};
  /* a comment mark never sits on the logo of its page: it moves to the left edge */
  for (const L of [scene.nodes, scene.whole || []]) { const taken = new Map(); for (const m of L) if ((m.kind === 'idea' || m.kind === 'chat') && m.w <= 40) { const f = L.filter(n => n.kind === 'file' && Math.abs(n.x-m.x) < n.w/2+14 && Math.abs(n.y-m.y) < n.h/2+14).sort((a,b) => Math.hypot(a.x-m.x,a.y-m.y)-Math.hypot(b.x-m.x,b.y-m.y))[0];
    if (f && m.x < f.x+f.w/2+7 && m.x+m.w/2 > f.x-2 && m.y-m.h/2 < f.y) { const k = taken.get(f) || 0; taken.set(f,k+1); m.x = f.x-f.w/2-3; m.y = f.y-5-k*15; } /* above the size, which is at the foot of the page */ } }
  const by = new Map(), nodes = scene.nodes.map(n => { const m = {n, id:n.id, l:1, a:1, vl:0, name:0, big:0, phase:seed(n.id)*6.28}; by.set(n.id,m); return m; });
  /* closed folders keep their room and depth: opening or closing one moves neither the rest nor the camera */
  const kept = scene.whole || (scene.nodes.some(n => !n.gone) ? scene.nodes.filter(n => !n.gone) : scene.nodes), x0 = Math.min(...kept.map(n => n.x-n.w/2)), x1 = Math.max(...kept.map(n => n.x+n.w/2)), y0 = Math.min(...kept.map(n => n.y-n.h/2)), y1 = Math.max(...kept.map(n => n.y+n.h/2+12));
  const CX = (x0+x1)/2, CY = (y0+y1)/2, W0 = x1-x0, H0 = y1-y0;
  const groups = (scene.whole || scene.nodes).filter(n => n.kind === 'folder').sort((a,b) => a.x-b.x), deep = new Map(groups.map((g,i) => [g.id, (i%2 ? 1 : -1)*(i%2 ? 80+seed(g.id)*55 : 115+seed(g.id)*105)]));
  const depth = n => { if (n.kind === 'core') return 30; if (n.kind === 'folder') return deep.get(n.id); const g = by.get(n.group)?.n, z = deep.get(n.group) ?? 0;
    const fan = g ? Math.sin(Math.atan2(n.y-g.y,n.x-g.x)*2+seed(g.id)*6)*26 : 0; return z+fan+(n.kind === 'file' ? 0 : 34); };
  /* The view sways and leans, and what is deeper moves less: folders and notes that are close to each other get depths
     close enough to never slide over one another. */
  const own = new Map(), pages = new Map((scene.whole || scene.nodes).map(n => [n.id,n])), high = n => { if (pages.has(n.page)) return high(pages.get(n.page)); /* a mark goes with its page */ if (n.kind === 'folder' || n.kind === 'core') return n.id; return n.kind === 'file' ? n.group ?? n.id : n.id; };
  { const all = (scene.whole || scene.nodes).filter(n => n.kind !== 'core' && !n.gone), lift = new Map(), tight = []; for (const n of all) if (!lift.has(high(n))) lift.set(high(n),0); const z = n => depth(n)+(lift.get(high(n)) || 0), wide = n => n.reach || n.w/2, foot = n => n.foot || 0;
    for (let i = 0; i < all.length; i++) for (let j = 0; j < i; j++) { const a = all[i], b = all[j]; if (high(a) === high(b) || a.kind === 'chat' || b.kind === 'chat') continue; const gx = Math.abs(a.x-b.x)-wide(a)-wide(b), gy = a.y < b.y ? b.y-b.h/2-a.y-a.h/2-foot(a) : a.y-a.h/2-b.y-b.h/2-foot(b), most = Math.max(gx/.15,gy/.1,0); if (most < 350) tight.push([a,b,most]); }
    for (let k = 0; k < 60; k++) { let any = false; for (const [a,b,most] of tight) { const d = z(a)-z(b), over = Math.abs(d)-most; if (over < 1) continue; any = true; const s = Math.sign(d)*over/2; lift.set(high(a),lift.get(high(a))-s); lift.set(high(b),lift.get(high(b))+s); } if (!any) break; }
    for (const n of all) own.set(n.id,z(n)); for (const n of all) if (own.has(n.page)) own.set(n.id,own.get(n.page)+4); }
  for (const m of nodes) m.z0 = own.get(m.id) ?? depth(m.n);
  /* every link picks the bend that crosses the fewest pages */
  const named = n => n.kind === 'folder' || n.label, half = n => Math.max(n.w/2,String(n.name).length*3+3);
  /* leaving downwards: below the name when there is one, or from the side of the page */
  const trim = (n,to,k) => { if (n.kind === 'file' && (to[1]-n.y)/(n.h/2+k) > Math.abs(to[0]-n.x)/(n.w/2+k)) { const side = to[0] < n.x ? -1 : 1; return named(n) ? [n.x+clamp(to[0]-n.x,-n.w*.3,n.w*.3),n.y+n.h/2+20] : [n.x+side*(n.w/2+k),n.y+n.h*.3]; }
 const dx = to[0]-n.x, dy = to[1]-n.y, s = Math.min((n.w/2+k)/(Math.abs(dx)||.01),(n.h/2+k)/(Math.abs(dy)||.01),1); return [n.x+dx*s,n.y+dy*s]; };
  /* a bend depends only on where things are, so it is looked for once: the last arrangements keep theirs */
  const shape = JSON.stringify(scene.nodes.map(n => [n.id,n.x,n.y,n.w,n.h,n.kind,n.name,n.label])), known = BENDS.get(shape) || new Map(); BENDS.delete(shape); BENDS.set(shape,known); while (BENDS.size > 12) BENDS.delete(BENDS.keys().next().value);
  const boxes = scene.nodes.map(n => { const w = half(n), f = n.kind === 'folder', named2 = f || n.kind === 'file'; return {n, x:n.x, y:n.y, w:n.w/2+4, h:n.h/2+4, w0:n.w/2+0, h0:n.h/2+0, r:Math.max(n.w/2+5,w+1), b:n.h/2+29, half:named2 ? w : -1, y0:n.y+(f ? 12 : n.h/2+2), y1:n.y+(f ? 28 : n.h/2+17), s:named(n) ? .9 : .35}; });
  const bend = (a,b,dx,dy) => { let best = 1e9, c, d; for (const k of [.06,-.06,.13,-.13,.21,-.21,.3,-.3,.4,-.4]) { const cc = [a.x+dx*.33-dy*k,a.y+dy*.33+dx*k], dd = [a.x+dx*.67-dy*k,a.y+dy*.67+dx*k]; let s = Math.abs(k)*(3+Math.hypot(dx,dy)/160); if (s >= best) continue;
    const from = trim(a,cc,5), to = trim(b,dd,5), l0 = Math.min(from[0],cc[0],dd[0],to[0]), l1 = Math.max(from[0],cc[0],dd[0],to[0]), t0 = Math.min(from[1],cc[1],dd[1],to[1]), t1 = Math.max(from[1],cc[1],dd[1],to[1]);
    const near = boxes.filter(o => o.x+o.r > l0 && o.x-o.r < l1 && o.y+o.b > t0 && o.y-o.b < t1); /* only what the bend can touch */
    for (let i = 1; i < 28 && s < best; i++) { const [k0,k1,k2,k3] = STEPS[i], x = k0*from[0]+k1*cc[0]+k2*dd[0]+k3*to[0], y = k0*from[1]+k1*cc[1]+k2*dd[1]+k3*to[1]; if (y < y0+4 || y > y1-4 || x < x0+4 || x > x1-4) s += 2;
      for (const o of near) { const n = o.n, u = Math.abs(x-o.x), v = Math.abs(y-o.y), end = n === a || n === b; if (!end && u < o.w && v < o.h) s += 1; if (u < o.half && y > o.y0 && y < o.y1) s += o.s; else if (end && u < o.w0 && v < o.h0) s += .5; } }
    if (s < best) { best = s; c = cc; d = dd; } } return [c,d]; };
  const links = scene.links.filter(l => by.has(l.a) && by.has(l.b)).map(l => {
    const A = by.get(l.a), B = by.get(l.b), a = A.n, b = B.n, dx = b.x-a.x, dy = b.y-a.y; let c, d;
    if (l.kind === 'branch') { const h = Math.abs(dx) > Math.abs(dy)*.8, u = h ? .5 : .16, v = h ? .16 : .5; c = [a.x+dx*u,a.y+dy*v]; d = [b.x-dx*u,b.y-dy*v]; }
    else if (l.kind !== 'link') { c = [a.x+dx*.33,a.y+dy*.33]; d = [a.x+dx*.67,a.y+dy*.67]; }
    else { const key = l.a+'\n'+l.b; let k = known.get(key); if (!k) known.set(key, k = bend(a,b,dx,dy)); c = k[0]; d = k[1]; }
    const link = l.kind === 'link', p = link ? trim(a,c,5) : [a.x,a.y], q = link ? trim(b,d,5) : [b.x,b.y];
    return {l, A, B, p, c, d, q, link, v:l.rest && !l.fresh ? 1 : 0, on:l.rest ? 1 : 0};
  });
  const order = {branch:0, twig:1, stem:2, link:3}; links.sort((a,b) => order[a.l.kind]-order[b.l.kind]);

  /* ---- atlas ---- */
  let theme, C, tex, cells = new Map(), imgs = {}, dead = false, gen = 0, settled, shownAt = 0; const ready = new Promise(r => { settled = r; });
  const pen = document.createElement('canvas').getContext('2d');
  const wide = (s,f) => { pen.font = f; return pen.measureText(s).width; };
  const isFile = n => n.kind === 'file', card = n => (n.kind === 'idea' || n.kind === 'chat') && n.w > 40;
  const letter = n => n.kind === 'folder' ? n.type || 13 : n.type > 12 ? n.type : n.w > 50 ? 11.6 : 10.8, nameFont = n => `${n.kind === 'folder' ? 600 : 500} ${letter(n)}px ${FONT}`;
  function rr(g,x,y,w,h,r) { g.beginPath(); g.roundRect(x,y,w,h,r); }
  function drawNode(g,n) { /* g is centred on the node, one unit is one map unit */
    const w = n.w/2, h = n.h/2, shade = on => { g.shadowColor = on ? C.cast : 'transparent'; g.shadowBlur = on ? 7*g.k : 0; g.shadowOffsetY = on ? 2.5*g.k : 0; };
    g.textAlign = 'center'; g.textBaseline = 'middle'; g.lineJoin = 'round';
    if (n.kind === 'core') { shade(1); g.fillStyle = C.root; rr(g,-w,-h,2*w,2*h,13); g.fill(); shade(0); g.fillStyle = C.rootInk; g.font = `650 ${n.type || 21}px ${FONT}`; g.fillText(n.name,0,1,2*w-16); return; }
    if (n.kind === 'folder') { const a = 20, y = -4; shade(1); g.fillStyle = C.dir2; g.beginPath(); g.moveTo(-a,y+13); g.lineTo(-a,y-13); g.quadraticCurveTo(-a,y-16,-a+3,y-16); g.lineTo(-5,y-16); g.lineTo(-1,y-11.500); g.lineTo(a-3,y-11.5); g.quadraticCurveTo(a,y-11.5,a,y-8.5); g.lineTo(a,y+13); g.closePath(); g.fill(); shade(0);
      const f = g.createLinearGradient(0,y-8,0,y+15); f.addColorStop(0,C.dir); f.addColorStop(1,C.dir2); g.fillStyle = f; rr(g,-a,y-7.5,2*a,22,3); g.fill(); g.strokeStyle = theme === 'dark' ? 'rgba(255,255,255,.3)' : 'rgba(255,255,255,.45)'; g.lineWidth = .7; g.beginPath(); g.moveTo(-a+3,y-7.2); g.lineTo(a-3,y-7.2); g.stroke(); return; }
    if (isFile(n)) { const s = n.w/40, k = 10*s, r = 3.2*s; shade(1); g.beginPath(); g.moveTo(-w+k,-h); g.lineTo(w-r,-h); g.quadraticCurveTo(w,-h,w,-h+r); g.lineTo(w,h-r); g.quadraticCurveTo(w,h,w-r,h); g.lineTo(-w+r,h); g.quadraticCurveTo(-w,h,-w,h-r); g.lineTo(-w,-h+k); g.closePath();
      const f = g.createLinearGradient(0,-h,0,h); f.addColorStop(0,C.top); f.addColorStop(1,C.page); g.fillStyle = f; g.fill(); shade(0); g.strokeStyle = C.edge; g.lineWidth = .8; g.stroke();
      g.beginPath(); g.moveTo(-w+k,-h); g.lineTo(-w+k,-h+k-2*s); g.quadraticCurveTo(-w+k,-h+k,-w+k-2*s,-h+k); g.lineTo(-w,-h+k); g.closePath(); g.fillStyle = C.fold; g.fill(); g.stroke();
      const im = imgs[n.icon], i = 18.5*s; if (im) g.drawImage(im,w-i-4.500*s,-h+4.5*s,i,i);
      if (n.size) { g.fillStyle = C.size; g.font = `650 ${11*s}px ${FONT}`; g.fillText(n.size,0,h-10.5*s,2*w-5*s); }
      if (n.err) { g.fillStyle = C.bg; g.beginPath(); g.arc(-w+1,-h+1,9.6,0,7); g.fill(); g.fillStyle = C.err; g.beginPath(); g.arc(-w+1,-h+1,8.2,0,7); g.fill(); g.fillStyle = C.errInk; g.font = `750 11px ${FONT}`; g.fillText(n.err,-w+1,-h+1.6); } return; }
    if (card(n)) { shade(1); g.fillStyle = C.note; rr(g,-w,-h,2*w,2*h,6); g.fill(); shade(0); g.strokeStyle = C.edge; g.lineWidth = .9; g.stroke(); g.fillStyle = C.noteInk; let L, f, px = (n.type || 11.5)*.957;
      for (; px >= 7; px -= .5) { f = `600 ${px}px ${FONT}`; L = ['']; for (const t of String(n.text || n.name).split(/\s+/)) { const m = (L[L.length-1]+' '+t).trim(); if (wide(m,f) > n.w-10 && L[L.length-1]) L.push(t); else L[L.length-1] = m; } if (L.length*px*1.22 <= n.h-5) break; }
      g.font = f; L.forEach((t,i) => g.fillText(t,0,(i-(L.length-1)/2)*px*1.22+.5,n.w-8)); return; }
    shade(1); const s = Math.min(n.w,n.h)/17; g.scale(s,s); g.fillStyle = C.note; g.strokeStyle = C.noteInk; g.lineWidth = 1.2; const b = new Path2D('M-5-8H5Q9-8 9-4V1Q9 5 5 5H1L-4 9.5V5H-5Q-9 5-9 1V-4Q-9-8-5-8Z'); g.fill(b); shade(0); g.stroke(b);
  }
  async function raster(mine) { /* in short turns, so the page never stops; what was there stays until all of it is ready */
    const want = [{key:'dot', w:20, h:20, draw:g => { g.fillStyle = '#fff'; g.fillStyle = C.hi; g.beginPath(); g.arc(0,0,8,0,7); g.fill(); }}];
    for (const {n} of nodes) { want.push({key:n.id, w:n.w+PAD*2, h:Math.max(n.h,34)+PAD*2, draw:g => drawNode(g,n)});
      if (n.kind === 'folder' || isFile(n)) { const f = nameFont(n); want.push({key:n.id+'\n', w:wide(n.name,f)+10, h:Math.max(20,letter(n)*1.6), draw:g => { g.font = f; g.textAlign = 'center'; g.textBaseline = 'middle'; g.lineJoin = 'round'; g.strokeStyle = C.bg; g.lineWidth = 3.4; g.globalAlpha = .85; g.strokeText(n.name,0,0); g.globalAlpha = 1; g.fillStyle = C.name; g.fillText(n.name,0,0); }}); } }
    want.sort((a,b) => b.h-a.h); const aw = Math.min(4096,gl.getParameter(gl.MAX_TEXTURE_SIZE)); let ah = 1, k = 6.5;
    for (;; k *= .95) { let x = 0, y = 0, row = 0; for (const c of want) { const w = Math.ceil(c.w*k)+4, h = Math.ceil(c.h*k)+4; if (x+w > aw) { x = 0; y += row; row = 0; } c.x = x; c.y = y; c.pw = w; c.ph = h; x += w; row = Math.max(row,h); } ah = y+row; if (ah <= aw) break; }
    const cv = document.createElement('canvas'), g = cv.getContext('2d'); cv.width = aw; cv.height = ah; g.k = k; g.imageSmoothingQuality = 'high';
    const put = new Map(); let turn = performance.now(); for (const c of want) { if (performance.now()-turn > 10) { await new Promise(r => setTimeout(r)); if (dead || mine !== gen || gl.isContextLost()) { cv.width = cv.height = 0; return false; } turn = performance.now(); } g.save(); g.beginPath(); g.rect(c.x,c.y,c.pw,c.ph); g.clip(); g.translate(c.x+c.pw/2,c.y+c.ph/2); g.scale(k,k); c.draw(g); g.restore(); put.set(c.key,{u:c.x/aw,v:c.y/ah,du:c.pw/aw,dv:c.ph/ah,w:c.pw/k/2,h:c.ph/k/2}); }
    cells = put; if (tex) gl.deleteTexture(tex); tex = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D,tex); gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL,true); gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,gl.RGBA,gl.UNSIGNED_BYTE,cv); gl.generateMipmap(gl.TEXTURE_2D);
    gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,gl.LINEAR_MIPMAP_LINEAR); for (const w of [gl.TEXTURE_WRAP_S,gl.TEXTURE_WRAP_T]) gl.texParameteri(gl.TEXTURE_2D,w,gl.CLAMP_TO_EDGE);
    const ani = gl.getExtension('EXT_texture_filter_anisotropic'); if (ani) gl.texParameteri(gl.TEXTURE_2D,ani.TEXTURE_MAX_ANISOTROPY_EXT,8); cv.width = cv.height = 0; return true;
  }
  function paint() {
    const m = getComputedStyle(host).color.match(/[\d.]+/g), dark = !!m && +m[0] > (+m[0] > 1 ? 127 : .5), next = dark ? 'dark' : 'light'; if (next === theme) return;
    theme = next; C = THEME[theme]; wrap.style.background = C.bg; back.style.opacity = dark ? .17 : .2; const mine = ++gen, set = window.MEMORIE_ICONS || {}; /* nothing is drawn before the logos are here, so no half-made frame is seen */
    const keys = [...new Set(scene.nodes.map(n => n.icon).filter(k => set[k]))];
    Promise.all(keys.map(k => { const im = new Image(); im.src = 'data:image/svg+xml,'+encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="${set[k].box}">${dark ? set[k].dark || set[k].light : set[k].light}</svg>`); return im.decode().then(() => [k,im],() => null); }))
      .then(r => { if (dead || mine !== gen || gl.isContextLost()) return; imgs = Object.fromEntries(r.filter(Boolean)); return raster(mine); }).then(ok => { if (!ok) return; shownAt ||= performance.now(); draw(0); wake(); settled(); });
  }

  /* ---- gl ---- */
  let PN = had?.PN, PL = had?.PL, nb, lb, nv, lv; const made = []; const NN = nodes.length*5+links.length*2+4, nd = new Float32Array(NN*12), ld = new Float32Array(Math.max(1,links.length)*15), SEG = 28;
  function prog(v,f) { const p = gl.createProgram(); for (const [t,s] of [[gl.VERTEX_SHADER,v],[gl.FRAGMENT_SHADER,f]]) { const o = gl.createShader(t); gl.shaderSource(o,s); gl.compileShader(o); if (!gl.getShaderParameter(o,gl.COMPILE_STATUS) && !gl.isContextLost()) console.error(gl.getShaderInfoLog(o)); gl.attachShader(p,o); } gl.linkProgram(p); const u = {}; for (let i = 0; i < gl.getProgramParameter(p,gl.ACTIVE_UNIFORMS); i++) { const k = gl.getActiveUniform(p,i).name; u[k] = gl.getUniformLocation(p,k); } return {p,u}; }
  function vao(shape,data,sizes) { const v = gl.createVertexArray(); gl.bindVertexArray(v); const q = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER,q); gl.bufferData(gl.ARRAY_BUFFER,new Float32Array(shape),gl.STATIC_DRAW); gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0,2,gl.FLOAT,false,0,0);
    const b = gl.createBuffer(), st = sizes.reduce((a,c) => a+c)*4; gl.bindBuffer(gl.ARRAY_BUFFER,b); gl.bufferData(gl.ARRAY_BUFFER,data.byteLength,gl.DYNAMIC_DRAW); let o = 0; sizes.forEach((s,i) => { gl.enableVertexAttribArray(i+1); gl.vertexAttribPointer(i+1,s,gl.FLOAT,false,st,o); gl.vertexAttribDivisor(i+1,1); o += s*4; }); made.push([v,q,b]); return [v,b]; }
  function build() { made.length = 0; PN ||= prog(NODE_V,NODE_F); PL ||= prog(LINE_V,LINE_F); [nv,nb] = vao([-1,-1,1,-1,-1,1,1,1],nd,[4,4,4]); [lv,lb] = vao(Array.from({length:SEG+1},(_,i) => [-1,i/SEG,1,i/SEG]).flat(),ld,[3,3,3,3,3]); gl.enable(gl.BLEND); gl.blendFunc(gl.ONE,gl.ONE_MINUS_SRC_ALPHA); }

  /* ---- camera: what the person set (goal), a spring that follows it, and a focus that approaches one node without moving it on screen ---- */
  let vw = 1, vh = 1, px = 1, D0 = 1500, clock = 0, raf = 0, last = 0, seen = true;
  const spring = v => ({v, d:0, to:v}), cam = {x:spring(0), y:spring(0), dist:spring(1500), yaw:spring(0), pitch:spring(0), f:spring(0), px:spring(0), py:spring(0), pz:spring(0), pox:spring(0), poy:spring(0), lx:spring(0), ly:spring(0), keep:spring(1)};
  const ease = (s,dt,w) => { if (calm.matches) { s.v = s.to; s.d = 0; return; } const a = s.v-s.to, b = s.d+w*a, e = Math.exp(-w*dt); s.v = s.to+(a+b*dt)*e; s.d = (s.d-w*b*dt)*e; };
  let state = {lit:null, selected:null, focus:null}, hover = null, pivot = null, view = null, moved = true, mouse = null;
  const place = () => { for (const m of nodes) { const k = (D0-m.z0)/D0; m.X = (m.n.x-CX)*k; m.Y = -(m.n.y-CY)*k; m.Z = m.z0; } };
  const world = (m,x,y,out,o) => { const k = (D0-m.z0)/D0; out[o] = m.x+(x-m.n.x)*k; out[o+1] = m.y-(y-m.n.y)*k; out[o+2] = m.z; };
  const basis = (yaw,pitch) => { const a = Math.cos(yaw), b = Math.sin(yaw), c = Math.cos(pitch), d = Math.sin(pitch); return [[a,0,-b],[-b*d,c,-a*d],[b*c,d,a*c]]; };
  const mul = (R,v) => R.map(r => r[0]*v[0]+r[1]*v[1]+r[2]*v[2]), un = (R,v) => [0,1,2].map(i => R[0][i]*v[0]+R[1][i]*v[1]+R[2][i]*v[2]);
  const project = p => { const v = mul(view.R,[p[0]-view.eye[0],p[1]-view.eye[1],p[2]-view.eye[2]]), z = Math.max(-v[2],1), k = vh/2/TAN/z; return [vw/2+v[0]*k, vh/2-v[1]*k, k, z]; };
  const push = spring(.14), turn = spring(1);
  /* the approach is chosen so that every lit node stays in the picture and none covers another */
  function frameLit() {
    const keepV = view, old = {}, L = state.lit && nodes.filter(m => state.lit.has(m.id)); if (!L || !pivot || vw < 2) { push.to = .12; turn.to = 1; return; }
    for (const k in cam) old[k] = cam[k].v; const op = push.v, ot = turn.v, c0 = clock; for (const k in cam) cam[k].v = cam[k].to; clock = 0; cam.lx.v = cam.ly.v = 0;
    cam.f.v = 0; look(); const box = m => { const z = m.Z+(m === pivot ? 0 : 7), s = project([m.X,m.Y,z]), t = m.n.kind === 'file' || m.n.kind === 'folder'; return [s[0],s[1],Math.max(m.n.w/2,t ? String(m.n.name).length*3 : 0)*s[2],m.n.h/2*s[2],(t ? 19 : 0)*s[2],m.n.w/2*s[2]]; };
    const out = b => Math.max(0,b[2]+12-b[0])+Math.max(0,b[0]+b[2]+12-vw)+Math.max(0,b[3]+12-b[1])+Math.max(0,b[1]+b[3]+b[4]+10-vh), free = L.filter(m => out(box(m)) < 14);
    cam.f.v = 1; let best = 1e9;
    for (const p of [.14,.1,.06,.03,0,-.04,-.08,-.13,-.19,-.26]) for (const t of [1,.5,0,-.5,-1,-1.6,-2.3]) { push.v = p; turn.v = t; look(); let c = (.14-p)*70+(1-t)*2; const B = L.map(box); free.forEach(m => { c += out(box(m))*6; });
      for (let i = 0; i < B.length; i++) for (let j = 0; j < i; j++) { if (L[i].n.w <= 40 && !L[i].n.size && L[i].n.kind !== 'folder' || L[j].n.w <= 40 && !L[j].n.size && L[j].n.kind !== 'folder') continue; const a = B[i], b = B[j], x = a[5]+b[5]+7-Math.abs(a[0]-b[0]), y = a[1] < b[1] ? a[1]+a[3]+a[4]-b[1]+b[3] : b[1]+b[3]+b[4]-a[1]+a[3]; if (x > 0 && y > 0) c += (4+Math.min(x,y))*5; }
      if (c < best) { best = c; push.to = p; turn.to = t; } }
    for (const k in cam) cam[k].v = old[k]; push.v = op; turn.v = ot; clock = c0; view = keepV;
  }
  function look() {
    const Q = cam, R = basis(Q.yaw.v,Q.pitch.v), P = [Q.px.v,Q.py.v,Q.pz.v], v = mul(R,[P[0]-Q.x.v,P[1]-Q.y.v,P[2]]), w = Math.max(60,Q.dist.v-v[2]), f = Q.f.v;
    const idle = calm.matches ? 0 : 1-.75*f, side = clamp(P[0]/(W0/2),-1,1), rise = clamp(P[1]/(H0/2),-1,1);
    const R2 = basis(clamp(Q.yaw.v+Q.lx.v*.07*(1-f)+Math.sin(clock*.21)*.06*idle+side*.15*turn.v*f,-.72,.72), clamp(Q.pitch.v-Q.ly.v*.045*(1-f)+Math.sin(clock*.16+1)*.034*idle-rise*.09*turn.v*f,-.72,.72));
    const near = w*(1-push.v*f)*(1+.07*Math.max(Math.abs(Q.lx.v),Math.abs(Q.ly.v))*(1-f)), /* leaning towards the pointer steps back a little, so the edges stay in view */
      hold = 1-(1-Q.keep.v)*f, off = un(R2,[(v[0]/w+Q.pox.v*f)*near*hold,(v[1]/w+Q.poy.v*f)*near*hold,-near]);
    view = {R:R2, eye:[P[0]-off[0],P[1]-off[1],P[2]-off[2]]};
  }
  /* the whole map, kept clear of what sits in the top right corner: it goes down just as far as it needs */
  let home = 0, before = null; const kin = kept.map(n => { const w = n.reach || n.w/2; return [n.x+w-CX, n.y-n.h/2-CY]; });
  function fit(now) { const [cw,ch] = on.corner?.() || [0,0]; before = null; for (let m = 0;; m += 8) { D0 = Math.max(Math.max((H0/2+26)*vh/Math.max(80,vh-m),(W0/2+26)*vh/vw)/TAN+20, vh/2/TAN/.84); home = m*D0*TAN/vh; const k = vh/2/TAN/D0; if (m > ch+16 || !cw || !kin.some(([x,y]) => vw/2+x*k > vw-cw-8 && vh/2+m/2+y*k < ch+8)) break; }
    place(); for (const [k,v] of [['x',0],['y',home],['dist',D0],['yaw',0],['pitch',0]]) { cam[k].to = v; if (now === true) { cam[k].v = v; cam[k].d = 0; } } wake(); }
  const aim = () => { const m = (state.lit && by.get(hover)) || by.get(state.focus) || (state.lit && by.get(state.selected)); cam.keep.to = by.has(hover) || !m ? cam.keep.to : .45; if (hover) cam.keep.to = 1;
    const was = cam.f.to; cam.f.to = m ? 1 : 0; if (m && (m !== pivot || !was)) {
    /* what is pointed at stays exactly where it is seen now */
    let ox = 0, oy = 0; if (m.id === hover && view && m.x !== undefined) { const s = project([m.x,m.y,m.z]), u = vh/2/TAN, v = mul(basis(cam.yaw.to,cam.pitch.to),[m.X-cam.x.to,m.Y-cam.y.to,m.Z]), w = Math.max(60,cam.dist.to-v[2]); ox = (s[0]-vw/2)/u-v[0]/w; oy = (vh/2-s[1])/u-v[1]/w; }
    const fresh = cam.f.v < .02; pivot = m; for (const [k,v] of [['px',m.X],['py',m.Y],['pz',m.Z],['pox',ox],['poy',oy]]) { cam[k].to = v; if (fresh) { cam[k].v = v; cam[k].d = 0; } } } if (m) frameLit(); wake(); };

  const atRest = (c = cam, d = D0, y = home) => Math.abs(c.dist.to-d) < 1 && Math.abs(c.x.to) < 1 && Math.abs(c.y.to-y) < 1; /* the whole map in view, whichever way it is turned */
  function measure() { const w = host.clientWidth || 1, h = host.clientHeight || 1, r = Math.min(devicePixelRatio || 1,window.memorieMapScale || 2), first = vw === 1, rest = atRest(), turned = [cam.yaw.to,cam.pitch.to]; if (w === vw && h === vh && r === px) return; vw = w; vh = h; px = r; canvas.width = Math.round(w*r); canvas.height = Math.round(h*r); if (first || rest) { fit(true); [cam.yaw.v,cam.pitch.v] = [cam.yaw.to,cam.pitch.to] = turned; } if (pivot) aim(); draw(0); /* a new size empties the canvas: it is filled again before anyone sees it */ wake(); }
  function draw(dt) {
    if (!tex || gl.isContextLost()) return;
    clock += calm.matches ? 0 : dt; for (const k in cam) ease(cam[k],dt,k === 'lx' || k === 'ly' ? 5 : k === 'f' ? 8 : k[0] === 'p' && k !== 'pitch' ? 9 : 11);
    ease(push,dt,9); ease(turn,dt,9); const shade = (theme === 'dark' ? .17 : .2)*(1-.4*cam.f.v); if (Math.abs(shade-(back.shade||0)) > .003) back.style.opacity = back.shade = shade;
    const lit = state.lit, k = calm.matches ? 1 : 1-Math.exp(-dt*9); look();
    const calmF = calm.matches ? 0 : 1-.8*cam.f.v;
    for (const m of nodes) { const is = !lit || lit.has(m.id) || m.id === hover; m.l += ((is ? 1 : 0)-m.l)*k; m.f = (m.f||0)+(((lit && is) ? 1 : 0)-(m.f||0))*k; m.name += ((m.n.label || m.n.kind === 'folder' || (lit && is) || m.id === hover || m.id === state.selected ? 1 : 0)-m.name)*k; m.big += ((m.id === hover ? 1 : m.id === state.selected ? .6 : 0)-m.big)*k;
      m.x = m.X; m.y = m.Y+Math.sin(clock*.6+m.phase)*1.6*calmF; m.z = m.Z+m.f*(m === pivot ? 0 : 7)-(1-m.l)*55+Math.sin(clock*.43+m.phase*2)*3*calmF; }
    /* news lights up once and lets go; what left the project fades where it stood */
    const age = shownAt ? (performance.now()-shownAt)/1000 : 0, glow = calm.matches || !shownAt || age > 2.4 ? 0 : Math.sin(Math.PI*Math.min(1,age/2.4))**2;
    for (const m of nodes) m.a += ((m.n.gone && shownAt ? 0 : 1)-m.a)*(calm.matches ? 1 : 1-Math.exp(-dt*5));
    let ln = 0, nn = 0; const dots = [], bgc = rgb(C.bg);
    const put = (x,y,z,s,cell,b,a) => { nd.set([x,y,z,s,cell.u,cell.v,cell.w,cell.h,b,a,cell.du,cell.dv],nn++*12); };
    for (const e of links) { const both = !lit || (e.A.l > .5 && e.B.l > .5), near = hover === e.l.a || hover === e.l.b || state.selected === e.l.a || state.selected === e.l.b, show = e.A.n.gone || e.B.n.gone ? +!shownAt : e.l.rest || (lit && both && (e.link || near)) || e.l.fresh && glow > .02 ? 1 : 0; e.v += (show-e.v)*k; e.on += ((both ? 1 : 0)-e.on)*k; if (e.v < .01) continue;
      const o = ln*15; world(e.A,...e.p,ld,o); world(e.A,...e.c,ld,o+3); world(e.B,...e.d,ld,o+6); world(e.B,...e.q,ld,o+9);
      const hot = lit && both ? 1 : e.l.fresh ? glow : 0, a = e.v*(.14+.86*e.on); ld[o+12] = e.l.kind === 'branch' ? clamp(e.l.w || 4,2.6,6) : e.link ? clamp(e.l.w || 1.6,1.2,2.6)+(e.l.fresh ? glow*1.2 : 0) : 1.35; ld[o+13] = e.link ? .82+.18*hot : e.l.kind === 'branch' ? .04+.2*hot : .1+.35*hot; ld[o+14] = a*(e.link ? 1 : .9); ln++;
      if (e.link) dots.push([ld[o],ld[o+1],ld[o+2],a],[ld[o+9],ld[o+10],ld[o+11],a]); }
    const dot = cells.get('dot'); for (const d of dots) put(d[0],d[1],d[2],.3,dot,1,d[3]);
    const back3 = view.R[2], far = m => (m.x-view.eye[0])*back3[0]+(m.y-view.eye[1])*back3[1]+(m.z-view.eye[2])*back3[2], sorted = nodes.slice().sort((a,b) => (a.big > .05)-(b.big > .05) || far(a)-far(b));
    const up = view.R[1];
    for (const m of sorted) { const c = cells.get(m.id), s = 1+m.big*.09, b = (.2+.8*m.l)*(1-.3*clamp((-m.z0-40)/180,0,1)*(lit && m.l > .5 ? .3 : 1)); if (!c || m.a < .01) continue;
      if (m.n.fresh && glow > .01) put(m.x,m.y,m.z,s*(1+4.5/Math.max(m.n.w,m.n.h)),c,-2,.75*glow*m.a);
      if (m.id === state.selected || m.big > .4) put(m.x,m.y,m.z,s*(1+3.2/Math.max(m.n.w,m.n.h)),c,-2,m.id === state.selected ? 1 : .55*m.big);
      if (m.n.kind !== 'folder') put(m.x+1.1,m.y-1.300,m.z-6,s,c,-(.25+.75*m.l),m.a);
      put(m.x,m.y,m.z,s,c,b,m.a);
      const t = cells.get(m.id+'\n'); if (t && m.name > .01) { const px1 = letter(m.n), near = Math.min(1,(m.n.kind === 'folder' ? 16 : 14)/(px1*Math.max(.01,vh/2/TAN/Math.max(60,-far(m))))), y = m.n.kind === 'folder' ? 11+px1*.7*near : m.n.h/2*s+px1*.88*near; /* near enough to be read, a name grows no more */ put(m.x-up[0]*y,m.y-up[1]*y,m.z-up[2]*y,near,t,1,m.a*m.name*(.22+.78*m.l)); } }
    gl.viewport(0,0,canvas.width,canvas.height); gl.clearColor(0,0,0,0); gl.clear(gl.COLOR_BUFFER_BIT);
    const F = [vh/vw/TAN,1/TAN], M = new Float32Array([0,1,2].flatMap(i => view.R.map(r => r[i])));
    const common = u => { gl.uniformMatrix3fv(u.uR,false,M); gl.uniform3fv(u.uEye,view.eye); gl.uniform2fv(u.uF,F); };
    gl.useProgram(PL.p); common(PL.u); gl.uniform2f(PL.u.uRes,canvas.width,canvas.height); gl.uniform1f(PL.u.uPx,px); gl.uniform3fv(PL.u.uLo,rgb(C.lo)); gl.uniform3fv(PL.u.uHi,rgb(C.hi)); gl.bindVertexArray(lv); gl.bindBuffer(gl.ARRAY_BUFFER,lb); gl.bufferSubData(gl.ARRAY_BUFFER,0,ld,0,ln*15); if (ln) gl.drawArraysInstanced(gl.TRIANGLE_STRIP,0,SEG*2+2,ln);
    /* pages turn half of the way with the camera, so they keep some tilt and stay readable */
    const half = i => { const v = view.R.map(r => r[i]), q = v.map((x,j) => x*.5+(j === i ? .5 : 0)), l = Math.hypot(...q); return q.map(x => x/l); };
    gl.useProgram(PN.p); common(PN.u); gl.uniform3fv(PN.u.uX,half(0)); gl.uniform3fv(PN.u.uY,half(1)); gl.uniform3fv(PN.u.uBg,bgc); gl.uniform3fv(PN.u.uSide,rgb(C.side)); gl.uniform3fv(PN.u.uInk,rgb(C.ink)); gl.bindTexture(gl.TEXTURE_2D,tex); gl.bindVertexArray(nv); gl.bindBuffer(gl.ARRAY_BUFFER,nb); gl.bufferSubData(gl.ARRAY_BUFFER,0,nd,0,nn*12); gl.drawArraysInstanced(gl.TRIANGLE_STRIP,0,4,nn);
    if (air && (!calm.matches || moved)) air.setNodes(nodes.filter(m => m.n.kind === 'folder' || m.n.kind === 'core').slice(0,12).map((m,i) => { const s = project([m.x,m.y,m.z]); return {x:s[0]*.42,y:s[1]*.42,r:44-i}; })); moved = false;
  }
  function frame(now) { raf = 0; if (dead || gl.isContextLost()) return; if (now-last < 13 && !calm.matches) { wake(); return; } const dt = clamp((now-last)/1000,0,.04); last = now; draw(dt); if (!calm.matches) wake(); }
  function wake() { moved = true; if (!raf && !dead && seen && !window.MemorieRest.still) raf = requestAnimationFrame(frame); }

  /* ---- pointer ---- */
  const at = m => { const s = project([m.x,m.y,m.z]), k = (D0-m.z0)/D0; return [s[0],s[1],s[2],s[3],k]; };
  const hit = (x,y,m,pad) => { const s = at(m), w = Math.max(m.n.w/2,m.n.kind === 'folder' ? 20 : 0)*s[2], h = m.n.h/2*s[2]; return Math.abs(x-s[0]) < w+pad && Math.abs(y-s[1]) < h+pad ? s[3] : 0; };
  let heldAt = 0, held = [0,0]; /* while the camera travels, a pointer that rests keeps what it chose */
  function pick(x,y) { const h = by.get(hover); if (h && performance.now()-heldAt < 700 && Math.hypot(x-held[0],y-held[1]) < 12) return h.id; if (h && hit(x,y,h,3)) return h.id; let best = null, z = 1e9; for (const m of nodes) { if (m.n.gone) continue; const d = hit(x,y,m,1); if (d && d < z) { z = d; best = m.id; } } if (!best && h && hit(x,y,h,12)) return h.id; return best; }
  /* links that carry a reason answer to the pointer when no node is under it */
  let over = null; function onLink(x,y,free) { let best = null, d = 7; if (free) for (const e of links) { if (!e.l.why || e.v < .3) continue; const w = [[e.A,e.p],[e.A,e.c],[e.B,e.d],[e.B,e.q]].map(([m,p]) => { const o = []; world(m,...p,o,0); return o; }); let a = project(w[0]);
      for (let i = 1; i <= 16; i++) { const t = i/16, u = 1-t, b = project([0,1,2].map(j => u*u*u*w[0][j]+3*u*u*t*w[1][j]+3*u*t*t*w[2][j]+t*t*t*w[3][j])), dx = b[0]-a[0], dy = b[1]-a[1], s = clamp(((x-a[0])*dx+(y-a[1])*dy)/(dx*dx+dy*dy||1),0,1), r = Math.hypot(x-a[0]-dx*s,y-a[1]-dy*s); if (r < d) { d = r; best = e.l; } a = b; } }
    if (best !== over) { over = best; on.link?.(best); } }
  let leaveT = 0; function setHover(id) { clearTimeout(leaveT); if (id === hover) return; const go = () => { hover = id; heldAt = performance.now(); held = mouse || held; wrap.style.cursor = id ? 'pointer' : 'grab'; aim(); on.hover?.(id); }; if (id === null) leaveT = setTimeout(go,90); else go(); }
  const local = e => { const b = wrap.getBoundingClientRect(); return [(e.clientX-b.left)*vw/(b.width||1),(e.clientY-b.top)*vh/(b.height||1)]; };
  function pan(dx,dy) { const k = cam.dist.to*TAN*2/vh, r = basis(cam.yaw.to,cam.pitch.to); cam.x.to = clamp(cam.x.to-(dx*r[0][0]-dy*r[1][0])*k,-W0*.6,W0*.6); cam.y.to = clamp(cam.y.to-(dx*r[0][1]-dy*r[1][1])*k,-H0*.6,H0*.6); wake(); }
  function zoomAt(f,x,y) { const a = cam.dist.to, b = clamp(a/f,D0*.2,D0*1.5), k = (a-b)*TAN*2/vh; cam.dist.to = b; cam.x.to = clamp(cam.x.to+(x-vw/2)*k,-W0*.6,W0*.6); cam.y.to = clamp(cam.y.to-(y-vh/2)*k,-H0*.6,H0*.6); wake(); }
  const down = new Map(); let drag = null;
  const ev = [
    [wrap,'pointerdown',e => { if (e.button > 1) return; const p = local(e); down.set(e.pointerId,p); wrap.setPointerCapture(e.pointerId); drag = {x:p[0],y:p[1],far:down.size > 1,id:pick(...p),pan:e.shiftKey || e.button === 1}; }],
    [wrap,'pointermove',e => { const p = local(e); mouse = p; cam.lx.to = p[0]/vw*2-1; cam.ly.to = p[1]/vh*2-1; const old = down.get(e.pointerId);
      if (!old) { if (e.pointerType !== 'touch') { const id = pick(...p); setHover(id); onLink(...p,!id); } wake(); return; } const dx = p[0]-old[0], dy = p[1]-old[1];
      if (down.size === 2) { const o = [...down].find(([i]) => i !== e.pointerId)[1], a = Math.hypot(old[0]-o[0],old[1]-o[1]), b = Math.hypot(p[0]-o[0],p[1]-o[1]); down.set(e.pointerId,p); if (a > 5) zoomAt(b/a,(p[0]+o[0])/2,(p[1]+o[1])/2); pan(dx/2,dy/2); return; }
      if (!drag.far && Math.hypot(p[0]-drag.x,p[1]-drag.y) < 4) return; down.set(e.pointerId,p); if (!drag.far) { drag.far = true; setHover(null); wrap.style.cursor = 'grabbing'; }
      if (drag.pan || e.shiftKey) pan(dx,dy); else { cam.yaw.to = clamp(cam.yaw.to-dx*.0032,-.61,.61); cam.pitch.to = clamp(cam.pitch.to+dy*.0032,-.61,.61); wake(); } }],
    [wrap,'pointerup',e => { if (!down.delete(e.pointerId) || !drag) return; if (!drag.far) { const m = by.get(drag.id); if (m?.n.kind === 'folder') on.folder?.(m.id); else on.select?.(m ? m.id : null); } if (!down.size) { drag = null; wrap.style.cursor = hover ? 'pointer' : 'grab'; } }],
    [wrap,'pointercancel',e => { down.delete(e.pointerId); if (!down.size) drag = null; }],
    [wrap,'pointerleave',() => { if (down.size) return; mouse = null; cam.lx.to = cam.ly.to = 0; onLink(0,0,false); setHover(null); }],
    [wrap,'wheel',e => { e.preventDefault(); const p = local(e), notch = e.deltaMode || (!e.deltaX && Math.abs(e.deltaY) >= 50 && Number.isInteger(e.deltaY)); if (e.ctrlKey || notch) zoomAt(Math.exp(-clamp(e.deltaY*(e.deltaMode ? 30 : 1),-160,160)*(e.ctrlKey && !notch ? .011 : .0022)),...p); else pan(-e.deltaX,-e.deltaY); }],
    [document,'memorierest',() => { last = performance.now(); wake(); }], [scheme,'change',() => paint()], [calm,'change',() => wake()],
    [canvas,'webglcontextlost',e => e.preventDefault()], [canvas,'webglcontextrestored',() => { tex = theme = PN = PL = null; build(); paint(); /* with its logos, also when it was lost before they were here */ }]];
  for (const [t,n,f] of ev) t.addEventListener(n,f,{passive:false});
  const ro = new ResizeObserver(measure), io = new IntersectionObserver(e => { seen = e[e.length-1].isIntersecting; last = performance.now(); wake(); }), mo = new MutationObserver(paint);
  build(); measure(); cam.px.v = cam.px.to = 0; if (from) resume(from); paint(); draw(0); ro.observe(host); io.observe(wrap); mo.observe(document.documentElement,{attributes:true,attributeFilter:['class','style','data-theme']});

  /* a newer version of the same project goes on from the camera and the light of the one before */
  function resume(o) {
    const dx = o.cx-CX, dy = CY-o.cy, rest = atRest(o.cam,o.d0,o.home); if (!rest) { D0 = o.d0; home = o.home; place(); before = o.before && {...o.before, x:o.before.x+dx, y:o.before.y+dy, mine:o.before.mine && [o.before.mine[0]+dx, o.before.mine[1]+dy, o.before.mine[2]]}; }
    for (const k in cam) Object.assign(cam[k],o.cam[k]); for (const k of ['x','px']) { cam[k].v += dx; cam[k].to += dx; } for (const k of ['y','py']) { cam[k].v += dy; cam[k].to += dy; }
    if (rest) { cam.x.to = 0; cam.y.to = home; cam.dist.to = D0; }
    Object.assign(push,o.push); Object.assign(turn,o.turn); clock = o.clock; mouse = o.mouse; hover = by.has(o.hover) ? o.hover : null; heldAt = performance.now(); held = mouse || held; wrap.style.cursor = hover ? 'pointer' : 'grab';
    pivot = by.get(o.pivot) || null; if (pivot) for (const [k,v] of [['px',pivot.X],['py',pivot.Y],['pz',pivot.Z]]) cam[k].to = v; else cam.f.to = 0;
    for (const m of nodes) { const w = o.nodes.get(m.id); if (w) for (const k of ['l','f','name','big']) m[k] = w[k] || 0; else m.a = 0; }
  }

  return {
    ready,
    leaveOff() { return {cx:CX, cy:CY, d0:D0, home, before, cam, push, turn, clock, mouse, hover, pivot:pivot?.id, nodes:by}; },
    setState(s) { state = {...state, ...s}; aim(); },
    zoom(f) { zoomAt(f,vw/2,vh/2); },
    fit() { fit(calm.matches); },
    /* what was opened or found comes close enough to be read; null goes back to where the person was, unless they moved since */
    show(ids) {
      const goal = () => [cam.x.to,cam.y.to,cam.dist.to], same = (a,b) => a.every((v,i) => Math.abs(v-b[i]) < 1);
      if (before && !same(before.mine,goal())) before = null;
      if (!ids) { if (before) { [cam.x.to,cam.y.to,cam.dist.to] = [before.x,before.y,before.dist]; before = null; wake(); } return; }
      const L = ids.map(i => by.get(i)).filter(Boolean); if (!L.length || vw < 2) return; const was = goal(), read = vh/2/TAN/1.1; /* a name is about 12 px */
      const b = [Math.min(...L.map(m => m.X-m.n.w/2)),Math.max(...L.map(m => m.X+m.n.w/2)),Math.min(...L.map(m => m.Y-m.n.h/2-14)),Math.max(...L.map(m => m.Y+m.n.h/2))], z = L.reduce((s,m) => s+m.Z,0)/L.length;
      const need = Math.max((b[1]-b[0])/2*vh/Math.max(120,vw-120),(b[3]-b[2])/2*vh/Math.max(120,vh-140))/TAN, d = Math.max(read,need)+z;
      if (L.length === 1 && view) { const m = L[0], s = project([m.X,m.Y,m.Z]), seen1 = s[0] > 60 && s[0] < vw-60 && s[1] > 60 && s[1] < vh-60; if (d < cam.dist.to || !seen1) { const dist = Math.min(d,cam.dist.to), u = (dist-m.Z)*TAN*2/vh, sx = clamp(s[0],vw*.3,vw*.7)-vw/2, sy = clamp(s[1],vh*.3,vh*.7)-vh/2; cam.dist.to = dist; cam.x.to = m.X-sx*u; cam.y.to = m.Y+sy*u; } }
      else if (d < D0) { cam.dist.to = d; cam.x.to = (b[0]+b[1])/2; cam.y.to = (b[2]+b[3])/2; } else { cam.dist.to = D0; cam.x.to = 0; cam.y.to = home; }
      before = {...(before || {x:was[0],y:was[1],dist:was[2]}), mine:goal()}; if (pivot && cam.f.to) aim(); wake();
    },
    screen(id) { const m = by.get(id); if (!m || !view) return null; const s = at(m); return {x:s[0], y:s[1], w:m.n.w*s[2], h:m.n.h*s[2]}; },
    destroy() { if (dead) return; dead = true; cancelAnimationFrame(raf); clearTimeout(leaveT); for (const [t,n,f] of ev) t.removeEventListener(n,f); ro.disconnect(); io.disconnect(); mo.disconnect(); wrap.remove(); /* out of the page first: a lost context flashes. Giving one back takes tens of milliseconds, so each waits for its own quiet frame */ setTimeout(() => air?.destroy(), 250); setTimeout(() => { if (gl.isContextLost()) return; if (tex) gl.deleteTexture(tex); tex = null; gl.bindVertexArray(null); for (const [v,...b] of made) { gl.deleteVertexArray(v); for (const o of b) gl.deleteBuffer(o); } canvas.width = canvas.height = 1; if (SPARE.length < 2) SPARE.push({canvas, gl, PN, PL}); else gl.getExtension('WEBGL_lose_context')?.loseContext(); }, 350); }
  };
}
window.MemorieMap3D = {mount};
})();
