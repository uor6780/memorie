/* The page's live scene: the map of a sample project, as Memorie arranges it (map.js), standing over its own contour lines.
   Cards, colours and contours are those of the interface (ui/map3d.js and ui/home.js); here the contours are real relief and
   the page's scroll flies the camera. Everything is computed per vertex, so a frame costs little, and nothing is drawn at rest. */
(() => {
'use strict';
const root = document.documentElement, stage = document.getElementById('stage'), canvas = document.createElement('canvas');
const gl = window.MAP && canvas.getContext('webgl2', {alpha:false, antialias:false, depth:false, stencil:false, powerPreference:'high-performance'});
/* without WebGL the page is two pictures: the second one waits in the page's noscript */
const flat = () => { root.className = 'js flat'; const n = document.getElementById('end'); if (n) n.outerHTML = n.textContent; };
if (!gl) return flat();

const EYE = `uniform mat3 uR; uniform vec3 uEye; uniform vec2 uF;
float haze(float z,float y){ return (1.-smoothstep(uFog.x,uFog.y,z))*(1.-smoothstep(uSky.x,uSky.y,y)); }`, HEAD = `#version 300 es
precision highp float; uniform vec2 uFog,uSky;`;
const FIELD = `uniform vec4 uS[12],uG,uPtr; uniform float uT,uFloor,uUnit,uRise;
vec2 field(vec2 p){ vec2 q=p+.13*vec2(sin(p.y*1.9+uT*.17+uG.w),sin(p.x*1.4-uT*.13));
  float c=cos(uG.z),s=sin(uG.z),a=dot(q,vec2(c,s))*.75,b=dot(q,vec2(c,s))*.9;
  for(int i=0;i<12;i++){ vec4 S=uS[i]; vec2 v=mat2(c,-s,s,c)*(q-S.xy); v.x*=uG.y; float d=sqrt(dot(v,v)+.05),e=S.w*exp(-d*.75),h=d*uG.x-uT*.42+S.z+uG.w*v.y; a+=e*sin(h); b+=e*sin(h*1.06+.7); }
  float m=length(p-uPtr.xy),n=uPtr.z*sin(m*8.-uT*2.4)*exp(-m*2.1)*.32; return vec2(a+n,b+n*.8); }`;
/* the ground is a grid laid on the screen and cast onto the relief, so its detail is the same near and far */
const LAND_V = `${HEAD} ${EYE}
layout(location=0) in vec2 g; uniform vec4 uSpan; out vec4 vF; out float vH;
${FIELD}
void main(){ vec2 q=mix(uSpan.xy,uSpan.zw,g); vec3 d=transpose(uR)*vec3(q/uF,-1.); float t=min((uFloor-uEye.z)/min(d.z,-.03),9000.); vec3 P=uEye+d*t; vec2 p=P.xy/uUnit,f=field(p);
  float fold=clamp((field(p+vec2(.0106,.01696)).x-f.x)*8.+.5,0.,1.); P.z+=f.x*uRise; vec3 v=uR*(P-uEye); float z=max(-v.z,1.);
  gl_Position=vec4(v.xy*uF,0.,z); vF=vec4(f,p.x*.1,p.y*.1); vH=fold*fold*(3.-2.*fold); }`;
const LAND_F = `${HEAD} ${EYE}
in vec4 vF; in float vH; uniform vec3 uC[4],uBg; uniform vec4 uRim; uniform float uDark,uPx,uT,uLand,uH; out vec4 o;
vec3 film(float x){ x=fract(x)*4.; int i=int(x); float f=x-float(i); f=f*f*(3.-2.*f); return mix(uC[i],uC[(i+1)&3],f); }
float hair(float f,float w){ float g=length(vec2(dFdx(f),dFdy(f)))+1e-5,d=abs(fract(f-.5)-.5)/g; return mix(clamp(w*.5+.5-d,0.,1.),min(w*g,1.),smoothstep(.22,.42,g)); }
void main(){ float l1=hair(vF.x*18.,1.05*uPx),l2=hair(vF.y*18.,.75*uPx),k=haze(1./gl_FragCoord.w,gl_FragCoord.y/uH)*uLand;
  vec3 a=film(vF.x*.34+vF.z+uT*.012),b=film(vF.y*.34+.22-vF.w+uT*.012),z;
  if(uDark>.5){ z=uBg+a*a*(.05+.42*vH*vH)+a*l1*(.16+.8*vH)+b*l2*(.1+.3*(1.-vH)); z=z/(1.+max(max(z.r,z.g),z.b)*.18); }
  else { z=mix(uBg,mix(vec3(1.),a,.62),.12+.62*vH*vH); z=mix(z,a*.7,l1*(.3+.65*vH)); z=mix(z,b*.8,l2*(.12+.3*(1.-vH))); }
  vec2 e=pow(abs((vF.zw*10.-uRim.xy)/uRim.zw),vec2(3.)); float r=pow(e.x+e.y,1./3.),g=length(vec2(dFdx(r),dFdy(r)))+1e-5,a1=clamp((1.-r)/g+.5,0.,1.); o=vec4(mix(uBg,z,k)*a1,a1); }`;
/* the side of the ground, once it has closed into one piece */
const WALL_V = `${HEAD} ${EYE}
layout(location=0) in vec2 q; ${FIELD}
uniform vec4 uRim; uniform float uDeep; out float vD,vA;
void main(){ vec2 n=vec2(cos(q.x),sin(q.x)),e=pow(abs(n),vec2(3.)); vec2 p=uRim.xy+uRim.zw*n/pow(e.x+e.y,1./3.); vec3 P=vec3(p*uUnit,mix(uFloor+field(p).x*uRise,uFloor-uDeep,q.y)); vec3 v=uR*(P-uEye); vD=q.y; vA=n.x; gl_Position=vec4(v.xy*uF,0.,max(-v.z,1.)); }`;
const WALL_F = `${HEAD}
in float vD,vA; uniform vec3 uTop,uLow; uniform float uOn; out vec4 o;
void main(){ o=vec4(mix(uTop,uLow,vD)*(1.-.12*vA),1.)*uOn; }`;
const NODE_V = `${HEAD} ${EYE}
layout(location=0) in vec2 q; layout(location=1) in vec4 P; layout(location=2) in vec4 S; layout(location=3) in vec4 A; uniform vec3 uX,uY; out vec2 vU; flat out vec4 vA; out float vZ;
void main(){ vec3 v=uR*(P.xyz-uEye+uX*q.x*S.z*P.w+uY*q.y*S.w*P.w); gl_Position=vec4(v.xy*uF,0.,max(-v.z,1.)); if(-v.z<30.) gl_Position=vec4(2.,2.,0.,1.);
  vU=S.xy+(q*vec2(.5,-.5)+.5)*A.zw; vA=A; vA.y*=smoothstep(70.,190.,-v.z); vZ=-v.z; }`;
const NODE_F = `${HEAD} ${EYE}
in vec2 vU; flat in vec4 vA; in float vZ; uniform sampler2D uTex; uniform vec3 uBg,uSide,uInk; uniform float uH; out vec4 o;
void main(){ vec4 t=texture(uTex,vU,-.7); float k=haze(vZ,gl_FragCoord.y/uH)*vA.y;
  if(vA.x<0.){ float a=smoothstep(.72,.96,t.a)*k; o=vec4((vA.x<-1.5?uInk:mix(uBg,uSide,-vA.x))*a,a); }
  else o=vec4(mix(uBg*t.a,t.rgb,vA.x),t.a)*k; }`;
const LINE_V = `${HEAD} ${EYE}
layout(location=0) in vec2 q; layout(location=1) in vec3 a; layout(location=2) in vec3 b; layout(location=3) in vec3 c; layout(location=4) in vec3 d; layout(location=5) in vec3 w; layout(location=6) in vec2 g;
uniform vec2 uRes; uniform float uPx; out float s,vZ; flat out float h; flat out vec2 k;
vec3 at(float t){ float u=1.-t; return uR*(u*u*u*a+3.*u*u*t*b+3.*u*t*t*c+t*t*t*d-uEye); }
void main(){ float T=mix(g.x,g.y,q.y); vec3 p=at(T),e=at(min(T+.02,1.)),f=at(max(T-.02,0.)); float z=max(-p.z,30.);
  vec2 n=(e.xy/max(-e.z,30.)-f.xy/max(-f.z,30.))*uF*uRes; n=normalize(n+1e-6); n=vec2(-n.y,n.x);
  float x=max(w.x*uF.y*uRes.y*.5/z,uPx*.9); h=x*.5+.5; s=q.x*(h+.5); k=w.yz; k.y*=smoothstep(60.,170.,-p.z); vZ=z; gl_Position=vec4(p.xy*uF/z+n*s*2./uRes,0.,1.); if(-p.z<30.) gl_Position=vec4(2.,2.,0.,1.); }`;
const LINE_F = `${HEAD} ${EYE}
in float s,vZ; flat in float h; flat in vec2 k; uniform vec3 uLo,uHi; uniform float uH; out vec4 o;
void main(){ float a=clamp(h-abs(s),0.,1.)*k.y*haze(vZ,gl_FragCoord.y/uH),r=s/h; vec3 c=mix(uLo,uHi,k.x)*(1.08-.3*r*r); o=vec4(c*a,a); }`;

const THEME = {
  dark: {bg:'#101214', page:'#2b2e31', top:'#34383b', edge:'#63686c', fold:'#4b5054', size:'#dfe2e4', name:'#eef0f1', dir:'#74797d', dir2:'#5a5f63', root:'#f4f5f5', rootInk:'#14171a', note:'#3f4448', noteInk:'#eceeef', err:'#ff7b6e', errInk:'#2b0b08', side:'#0a0b0c', lo:'#5b6165', hi:'#f0f2f3', ink:'#ffffff', pile:'#e6e9ea', wall:['#34383c','#1a1d20'], cast:'rgba(0,0,0,.5)'},
  light:{bg:'#ffffff', page:'#ffffff', top:'#ffffff', edge:'#b4b9bd', fold:'#e2e5e7', size:'#43484c', name:'#1a1d1f', dir:'#6b7378', dir2:'#565d62', root:'#16191b', rootInk:'#ffffff', note:'#f4f5f6', noteInk:'#24282b', err:'#cf3226', errInk:'#ffffff', side:'#a3a9ad', lo:'#bcc1c5', hi:'#33393d', ink:'#16191b', pile:'#23282b', wall:['#dfe3e6','#b9bfc4'], cast:'rgba(20,28,34,.22)'}};
const rgb = h => [1,3,5].map(i => parseInt(h.slice(i,i+2),16)/255), clamp = (v,a,b) => Math.max(a,Math.min(b,v)), mix = (a,b,t) => a+(b-a)*t, step = (a,b,x) => { x = clamp((x-a)/(b-a),0,1); return x*x*(3-2*x); };
const FILM = ['#0f8f8c','#e3b04b','#d9583b','#1c5f86'].flatMap(rgb), FONT = '-apple-system,BlinkMacSystemFont,"Segoe UI",system-ui,sans-serif', TAN = Math.tan(.28), PAD = 11, UNIT = 500, LOW = -270, RISE = 64;
const calm = matchMedia('(prefers-reduced-motion: reduce)'), night = matchMedia('(prefers-color-scheme: dark)'), tall = matchMedia('(max-aspect-ratio:4/5)');

/* the last frame: the camera, how much agents, cards and the project's own card grow there, the thickness and depth of a sheet,
   and where the agents (Claude Code first) and its pile stand, to the reader's right and away from the reader */
const END = {
  wide:{pose:{x:204, y:95, z:0, far:2780, turn:-.12, tilt:.8}, size:1.8, grow:.15, core:.9, keep:3, down:70, sheet:6.8, depth:1, page:1.05, spots:[[790,-290],[-800,200],[-760,-330],[720,440]], pile:[204,50], left:.6},
  tall:{pose:{x:46, y:20, z:0, far:5250, turn:-1.4, tilt:.62}, size:3.1, grow:.5, core:1.4, keep:3, down:0, sheet:7.8, depth:.55, page:1.15, spots:[[-455,-1230],[-540,800],[0,812],[540,800]], pile:[325,-70], left:.2}}, RIM = [1.42,1.2];
/* ---- the project ---- */
const [CORE, FOLDER, FILE, IDEA, CHAT] = [0,1,2,3,4], at = new Map();
const nodes = MAP.nodes.map(([kind,name,x,y,z,w,h,size,icon,err,label,id],i) => { const n = {i, kind, name, x, y, z, w, h, size, icon, err, id, v:1, grow:0, named:label || kind === FOLDER, l:1, big:0, hot:0, say:0, phase:(i*2.399)%6.283, card:kind === IDEA && w > 40, p:[0,0,0]}; at.set(id,n); return n; });
const links = MAP.links.map(([a,b,kind,w,rest,...o]) => ({a:nodes[a], b:nodes[b], kind, w, rest, o, v:rest, g:0, heat:0, from:0})).sort((a,b) => a.kind-b.kind);
/* a few cards step aside, so none covers another's name while the camera goes by */
for (const [id,x,y,z] of [['#trees-block-the-signal',40,64,40],['CLAUDE.md',32,-24,-40],['README.md',-24,-16,0],['src',-56,-16,0],['src/config.ts',16,48,40],['AGENTS.md',-8,0,0]]) { const n = at.get(id); n.x += x; n.y += y; n.z += z; }
/* a comment mark hangs from the corner of its card, however the camera is turned */
for (const e of links) if (e.kind === 2 && e.a.kind === CHAT) e.a.host = [e.b, e.a.x-e.b.x, e.a.y-e.b.y];
const near = n => links.filter(e => e.kind && (e.a === n || e.b === n)), tie = (a,b) => links.find(e => (e.a === a && e.b === b) || (e.a === b && e.b === a));
/* the second frame: the whole memory as one piece, the agents plugged into it, and what one of them carries when it starts */
const AGENT = 5, HUB = nodes.find(n => n.kind === CORE), MID = [0,1].map(i => { const v = nodes.map(n => i ? n.y : n.x); return (Math.min(...v)+Math.max(...v))/2; });
const agents = [['claude','Claude Code'],['agents','Codex'],['cursor','Cursor'],['gemini','Gemini']].map(([icon,name],i) => ({kind:AGENT, i:icon, icon, name, w:54, h:54, l:1, big:0, hot:0, say:1, grow:0, v:0, p:[0,0,0], phase:i}));
/* two heights to one scale: the tokens of the published test without Memorie and with it, or an illustration while there is none (tools/figures.mjs) */
const SHEETS = document.querySelector('.pile').dataset.sheets.split(' ').map(Number);
/* in the last frame every folder, note and open error stays, with the files that say most: those with errors, notes or more links */
const parent = new Map(MAP.links.filter(l => l[2] < 3).map(l => [nodes[l[1]],nodes[l[0]]])), worth = n => (n.err ? 100 : 0)+links.reduce((a,e) => a+(e.a !== n && e.b !== n ? 0 : e.a.card || e.b.card ? 40 : e.kind === 3 ? 1 : 0),0);
const peers = new Map(); for (const n of nodes) if (n.kind === FILE) { const f = parent.get(n) || HUB; if (!peers.has(f)) peers.set(f,[]); peers.get(f).push(n); } for (const l of peers.values()) l.map(n => [worth(n),n]).sort((a,b) => b[0]-a[0]).forEach(([,n],i) => n.rank = i);
/* news travels along real links: the sample project's own feature first, then two more */
const NEWS = [['src/ui/Recorder.tsx','src/trails/record.ts','src/sync/queue.ts','src/sync/engine.ts'],['src/ui/MapView.tsx','src/map/renderer.ts','src/map/tiles.ts','src/storage/pack.ts'],['docs/sync.md','src/sync/merge.ts','src/trails/trail.ts','src/trails/gpx.ts']].map(c => c.map(k => at.get(k)));
const sources = new Float32Array(48); nodes.filter(n => n.kind < FILE).slice(0,12).forEach((n,i) => sources.set([n.x/UNIT, n.y/UNIT, i*2.4, Math.min(.8,.3+(44-i)/120)],i*4));

/* ---- the camera: where it looks, how far, how it is turned and tilted. Between frames it goes down among the cards ---- */
const FLIGHT = {
  wide:[{x:-52, y:282, z:-60, far:1330, turn:-1.05, tilt:.68}, {x:-110, y:-107, z:-125, far:36, turn:-.925, tilt:1.11}, END.wide.pose],
  tall:[{x:-135, y:108, z:-60, far:1560, turn:.3, tilt:.74}, {x:57, y:15, z:-125, far:-297, turn:.99, tilt:1.08}, END.tall.pose]};
const AIR = [{fog:[900,2300], sky:[.56,.8]}, {fog:[700,1900], sky:[.8,1.05]}, {fog:[9000,12000], sky:[1.6,1.8]}];
let vw = 1, vh = 1, px = 1, cap = 2, clock = 40, pace = 0, raf = 0, last = 0, until = 0, ready = false, theme, C, tex, cells, imgs, view, aim = 0, now = 0, speed = 0, words = .25;
const lean = {x:0, y:0, tx:0, ty:0}, ripple = {x:0, y:0, on:0, to:0}; let mouse = null, hover = null, news = {c:0, i:-1, t:-1.2};
const bez = (a,b,c,t) => { const u = 1-t; return u*u*a+2*u*t*b+t*t*c; };
function look(p) {
  /* the last frame leaves the words their room, however short the window is */
  const F = FLIGHT[tall.matches ? 'tall' : 'wide'], t = step(0,.7,p), q = {}; for (const k in F[0]) q[k] = bez(F[0][k],F[1][k],F[2][k],t);
  const free = 1-.7*t, h = q.turn+lean.x*.085*free+Math.sin((clock-40)*.2)*.03*free, a = clamp(q.tilt-lean.y*.05*free+Math.sin((clock-40)*.15)*.014*free,0,1.22), ch = Math.cos(h), sh = Math.sin(h), ca = Math.cos(a), sa = Math.sin(a);
  const right = [ch,sh,0], back = [sa*sh,-sa*ch,ca], up = [-ca*sh,ca*ch,sa], room = Math.min(1,(1-words)/.75), fit = tall.matches ? .462/(vw/vh) : 1.56/(vw/vh), far = q.far*mix(1,Math.max(fit,1/room),t), rise = (.5/room-.5)*2*TAN*q.far*t;
  /* cards stand up towards the reader and keep a little of the tilt */
  const lift = mix(1,.82,step(0,1,a)), u = [up[0]*lift+0*(1-lift), up[1]*lift, up[2]*lift+(1-lift)], n = Math.hypot(...u), two = (k) => { const s = t < .5 ? 0 : 1, f = t < .5 ? t*2 : t*2-1; return AIR[s][k].map((v,i) => mix(v,AIR[s+1][k][i],f)); };
  view = {R:[right,up,back], eye:[q.x,q.y,q.z].map((v,i) => v+back[i]*far+up[i]*rise), X:right, Y:u.map(v => v/n), fog:two('fog').map(v => tall.matches ? v+300*(1-t) : v), sky:two('sky'), t, end:[Math.cos(end.pose.turn),Math.sin(end.pose.turn)], F:[vh/vw/TAN,1/TAN]};
}
/* the height of the ground under a card, to lay its shadow there (the same waves as LAND_V) */
function height(x,y) { const T = clock, qx = x+.13*Math.sin(y*1.9+T*.17+.3), qy = y+.13*Math.sin(x*1.4-T*.13), c = Math.cos(.5), s = Math.sin(.5); let a = (qx*c+qy*s)*.75;
  for (let i = 0; i < 48; i += 4) { const X = qx-sources[i], Y = qy-sources[i+1], u = X*c+Y*s, v = Y*c-X*s, d = Math.sqrt(u*u+v*v+.05); a += sources[i+3]*Math.exp(-d*.75)*Math.sin(d*5.2-T*.42+sources[i+2]+.3*v); } return FLOOR+a*RISE; }
/* the agents stand around the piece, on the sides the reader sees */
let end = END.wide, FLOOR = LOW, whole = 0;
function place() { end = END[tall.matches ? 'tall' : 'wide']; const c = Math.cos(end.pose.turn), s = Math.sin(end.pose.turn); agents.forEach((n,i) => { const [x,y] = end.spots[i]; n.at = [x,y]; n.x = MID[0]+x*c-y*s; n.y = MID[1]+x*s+y*c; n.z = 20; n.grow = end.size-1; n.up = tall.matches && y > 0 ? -1 : 1; /* a name stays out of its own line's way */
    /* its line ends where it meets the piece */
    const d = [n.x-MID[0],n.y-MID[1]], r = Math.cbrt(Math.abs(d[0]/UNIT/RIM[0])**3+Math.abs(d[1]/UNIT/RIM[1])**3); n.to = [MID[0]+d[0]/r*.93,MID[1]+d[1]/r*.93,-30]; });
  spread(c,s); }
/* the last frame gives every card its own room: those that would cover another step aside, as little as they can */
function spread(c,s) { const held = [lean.x,lean.y,clock]; lean.x = lean.y = 0; clock = 40; look(1); [lean.x,lean.y,clock] = held; const flatten = Math.cos(end.pose.tilt), g = 1+end.grow, list = [];
  for (const n of nodes) { n.keep = n.kind === CHAT ? 0 : n.kind !== FILE || n.rank < end.keep || worth(n) >= 40 ? 1 : 0; n.to = [n.x,n.y,n.z*.35]; if (n.kind === CHAT) continue; if (!n.keep) continue;
    const [x,y,k] = project(n.to), z = k*(n === HUB ? 1+end.core : g), name = n.kind === FOLDER ? wide(n.name,nameFont(n))/2 : 0, b = n.kind === FOLDER ? [Math.max(23,name+3),23,Math.max(23,name+3),30] : n === HUB ? [n.w/2+6,n.h/2+6,n.w/2+6,n.h/2+6] : [n.w/2+4,n.h/2+4,n.w/2+4,n.h/2+4]; if (n.err) { b[0] += 8; b[1] += 8; }
    for (const m of nodes) if (m.host && m.host[0] === n) { b[0] = Math.max(b[0],m.w/2-m.host[1]+2); b[1] = Math.max(b[1],m.h/2+m.host[2]+2); b[2] = Math.max(b[2],m.w/2+m.host[1]+2); b[3] = Math.max(b[3],m.h/2-m.host[2]+2); }
    list.push({n, x, y, x0:x, y0:y, down:n === HUB ? 0 : end.down*k, k, b:b.map(v => v*z), fixed:n === HUB}); }
  for (const a of agents) { const [x,y,k] = project(a.to); list.push({x, y, k, b:[22,22,22,22].map(v => v*k*g), fixed:true}); }
  const world = q => { const u = (q.x-q.x0)/q.k, v = -(q.y-q.y0)/q.k/flatten; return [q.n.x+u*c-v*s,q.n.y+u*s+v*c]; };
  for (let t = 0; t < 300; t++) { const pull = t < 200 ? .012 : 0;
    for (let i = 0; i < list.length; i++) for (let j = i+1; j < list.length; j++) { const A = list[i], B = list[j], ox = Math.min(A.x+A.b[2]-B.x+B.b[0],B.x+B.b[2]-A.x+A.b[0]); if (ox <= 0) continue; const oy = Math.min(A.y+A.b[3]-B.y+B.b[1],B.y+B.b[3]-A.y+A.b[1]); if (oy <= 0) continue;
      const m = A.fixed || B.fixed ? 1 : .5, a = A.fixed ? 0 : m, b = B.fixed ? 0 : m; if (ox < oy) { const q = (A.x+A.b[2]-B.x+B.b[0] < B.x+B.b[2]-A.x+A.b[0] ? -ox : ox)*.7; A.x += q*a; B.x -= q*b; } else { const q = (A.y+A.b[3]-B.y+B.b[1] < B.y+B.b[3]-A.y+A.b[1] ? -oy : oy)*.7; A.y += q*a; B.y -= q*b; } }
    for (const q of list) if (!q.fixed) { q.x += (q.x0-q.x)*pull; q.y += (q.y0+q.down-q.y)*pull; const [X,Y] = world(q), dx = X-MID[0], dy = Y-MID[1], r = Math.cbrt(Math.abs(dx/UNIT/RIM[0])**3+Math.abs(dy/UNIT/RIM[1])**3)/.85; if (r > 1) { const mx = dx/r-dx, my = dy/r-dy; q.x += (mx*c+my*s)*q.k; q.y -= (-mx*s+my*c)*flatten*q.k; } } }
  for (const q of list) if (q.n) { [q.n.to[0],q.n.to[1]] = world(q);
    /* perspective: land exactly where the card was given room */
    for (let i = 0; i < 3; i++) { const [x,y] = project(q.n.to), u = (q.x-x)/q.k, v = (y-q.y)/q.k/flatten; q.n.to[0] += u*c-v*s; q.n.to[1] += u*s+v*c; } } }
const project = P => { const d = [0,1,2].map(i => P[i]-view.eye[i]), v = view.R.map(r => r[0]*d[0]+r[1]*d[1]+r[2]*d[2]), k = vh/2/TAN/Math.max(-v[2],1); return [vw/2+v[0]*k, vh/2-v[1]*k, k, -v[2]]; };
const ground = (x,y) => { const a = (x/vw*2-1)/view.F[0], b = (1-y/vh*2)/view.F[1], d = [0,1,2].map(i => view.R[0][i]*a+view.R[1][i]*b-view.R[2][i]), t = Math.min((FLOOR-view.eye[2])/Math.min(d[2],-.03),9000); return [(view.eye[0]+d[0]*t)/UNIT,(view.eye[1]+d[1]*t)/UNIT]; };

/* ---- atlas: every card drawn once with canvas 2D, in short turns ---- */
const pen = document.createElement('canvas').getContext('2d'), wide = (s,f) => { pen.font = f; return pen.measureText(s).width; };
const nameFont = n => n.kind === FOLDER ? `600 13px ${FONT}` : `500 ${n.w > 50 ? 11.6 : 10.8}px ${FONT}`;
function drawNode(g,n,k,bare) {
  const w = n.w/2, h = n.h/2, shade = on => { g.shadowColor = on ? C.cast : 'transparent'; g.shadowBlur = on ? 7*k : 0; g.shadowOffsetY = on ? 2.5*k : 0; }, box = r => { g.beginPath(); g.roundRect(-w,-h,2*w,2*h,r); };
  g.textAlign = 'center'; g.textBaseline = 'middle'; g.lineJoin = 'round';
  if (n.kind === CORE) { shade(1); g.fillStyle = C.root; box(13); g.fill(); shade(0); g.fillStyle = C.rootInk; g.font = `650 21px ${FONT}`; g.fillText(n.name,0,1,2*w-16); return; }
  if (n.kind === FOLDER) { const a = 20, y = -4; shade(1); g.fillStyle = C.dir2; g.fill(new Path2D(`M${-a} ${y+13}V${y-13}Q${-a} ${y-16} ${-a+3} ${y-16}H-5L-1 ${y-11.5}H${a-3}Q${a} ${y-11.5} ${a} ${y-8.5}V${y+13}Z`)); shade(0);
    const f = g.createLinearGradient(0,y-8,0,y+15); f.addColorStop(0,C.dir); f.addColorStop(1,C.dir2); g.fillStyle = f; g.beginPath(); g.roundRect(-a,y-7.5,2*a,22,3); g.fill(); g.strokeStyle = theme === 'dark' ? 'rgba(255,255,255,.3)' : 'rgba(255,255,255,.45)'; g.lineWidth = .7; g.beginPath(); g.moveTo(-a+3,y-7.2); g.lineTo(a-3,y-7.2); g.stroke(); return; }
  if (n.kind === FILE) { const s = n.w/40, c = 10*s, r = 3.2*s; shade(1); g.beginPath(); g.moveTo(-w+c,-h); g.lineTo(w-r,-h); g.quadraticCurveTo(w,-h,w,-h+r); g.lineTo(w,h-r); g.quadraticCurveTo(w,h,w-r,h); g.lineTo(-w+r,h); g.quadraticCurveTo(-w,h,-w,h-r); g.lineTo(-w,-h+c); g.closePath();
    const f = g.createLinearGradient(0,-h,0,h); f.addColorStop(0,C.top); f.addColorStop(1,C.page); g.fillStyle = f; g.fill(); shade(0); g.strokeStyle = C.edge; g.lineWidth = .8; g.stroke();
    g.beginPath(); g.moveTo(-w+c,-h); g.lineTo(-w+c,-h+c-2*s); g.quadraticCurveTo(-w+c,-h+c,-w+c-2*s,-h+c); g.lineTo(-w,-h+c); g.closePath(); g.fillStyle = C.fold; g.fill(); g.stroke();
    const i = (bare ? 27 : 18.5)*s; if (imgs[n.icon]) g.drawImage(imgs[n.icon],bare ? -i/2 : w-i-4.5*s,bare ? -i/2+3*s : -h+4.5*s,i,i);
    if (n.size && !bare) { g.fillStyle = C.size; g.font = `650 ${11*s}px ${FONT}`; g.fillText(n.size,0,h-10.5*s,2*w-5*s); }
    if (n.err) { const e = bare ? 1.35 : 1; g.fillStyle = C.bg; g.beginPath(); g.arc(-w+1,-h+1,8.2*e+1.4,0,7); g.fill(); g.fillStyle = C.err; g.beginPath(); g.arc(-w+1,-h+1,8.2*e,0,7); g.fill(); g.fillStyle = C.errInk; g.font = `750 ${11*e}px ${FONT}`; g.fillText(n.err,-w+1,-h+1.6); } return; }
  if (n.kind === AGENT) { shade(1); const f = g.createLinearGradient(0,-h,0,h); f.addColorStop(0,C.top); f.addColorStop(1,C.page); g.fillStyle = f; box(14); g.fill(); shade(0); g.strokeStyle = C.edge; g.lineWidth = .8; g.stroke(); const m = imgs[Object.keys(MAP.icons).indexOf(n.icon)]; if (m) g.drawImage(m,-16,-16,32,32); return; }
  if (n.card) { shade(1); g.fillStyle = C.note; box(6); g.fill(); shade(0); g.strokeStyle = C.edge; g.lineWidth = .9; g.stroke(); g.fillStyle = C.noteInk; let L, f, s = 11;
    for (; s >= 7; s -= .5) { f = `600 ${s}px ${FONT}`; L = ['']; for (const t of n.name.split(' ')) { const m = (L.at(-1)+' '+t).trim(); if (wide(m,f) > n.w-10 && L.at(-1)) L.push(t); else L[L.length-1] = m; } if (L.length*s*1.22 <= n.h-5) break; }
    g.font = f; L.forEach((t,i) => g.fillText(t,0,(i-(L.length-1)/2)*s*1.22+.5,n.w-8)); return; }
  shade(1); const s = Math.min(n.w,n.h)/17; g.scale(s,s); g.fillStyle = C.note; g.strokeStyle = C.noteInk; g.lineWidth = 1.2; const b = new Path2D('M-5-8H5Q9-8 9-4V1Q9 5 5 5H1L-4 9.5V5H-5Q-9 5-9 1V-4Q-9-8-5-8Z'); g.fill(b); shade(0); g.stroke(b);
}
const rest = () => new Promise(r => { const c = new MessageChannel(); c.port1.onmessage = r; c.port2.postMessage(0); });
let made = 0;
async function atlas() {
  const mine = ++made, next = night.matches ? 'dark' : 'light', old = C; theme = next; C = THEME[theme];
  imgs = await Promise.all(Object.values(MAP.icons).map(i => { const m = new Image(); m.src = 'data:image/svg+xml,'+encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="${i.box}">${theme === 'dark' && i.dark || i.light}</svg>`); return m.decode().then(() => m,() => null); }));
  const sharp = Math.min(devicePixelRatio || 1,2) > 1.2 ? 1 : .66, want = [{key:'shade', w:64, h:64, k:2, draw:g => { const f = g.createRadialGradient(0,0,2,0,0,31); for (let i = 0; i <= 6; i++) f.addColorStop(i/6,`rgba(${theme === 'dark' ? '0,0,0' : '24,34,42'},${(1-i/6)**2*(1+i/3)})`); g.fillStyle = f; g.fillRect(-32,-32,64,64); }}, {key:'dot', w:20, h:20, k:3, draw:g => { g.fillStyle = C.hi; g.beginPath(); g.arc(0,0,8,0,7); g.fill(); }}, {key:'mark', w:40, h:40, k:4, draw:g => { const b = new Path2D('M-11-11H11Q15-11 15-7V5Q15 9 11 9H1L-6 15V9H-11Q-15 9-15 5V-7Q-15-11-11-11Z'); g.fillStyle = C.note; g.fill(b); g.strokeStyle = C.hi; g.lineWidth = 2.4; g.lineJoin = 'round'; g.stroke(b); }}, ...['sheet','ghost'].map(key => ({key, w:84, h:104, k:3, draw:g => { g.beginPath(); g.roundRect(-38,-48,76,96,5); if (key === 'sheet') { g.fillStyle = C.page; g.fill(); } g.strokeStyle = key === 'sheet' ? C.pile : C.edge; g.lineWidth = key === 'sheet' ? 1.7 : 1.1;  g.stroke(); if (key === 'sheet') { g.fillStyle = C.edge; for (let i = 0; i < 6; i++) { g.beginPath(); g.roundRect(-26,-32+i*12,[52,44,50,34,48,26][i],3.4,1.7); g.fill(); } } }}))];
  for (const n of [...nodes,...agents]) { const k = (n.kind === AGENT ? 3.2 : 4)*sharp; want.push({key:n.i, w:n.w+PAD*2, h:Math.max(n.h,34)+PAD*2, k, draw:g => drawNode(g,n,k)}); if (n.kind === FILE) want.push({key:'far'+n.i, w:n.w+PAD*2, h:Math.max(n.h,34)+PAD*2, k:1.6*sharp, draw:g => drawNode(g,n,1.6*sharp,true)});
    if (n.kind === AGENT) want.push({key:'n'+n.i, w:110, h:24, k, draw:g => { g.textAlign = 'center'; g.textBaseline = 'middle'; g.lineJoin = 'round'; g.strokeStyle = C.bg; g.lineWidth = 4; for (const [t,f,y] of [[n.name,`640 13px ${FONT}`,0]]) { g.font = f; g.strokeText(t,0,y); g.fillStyle = C.name; g.fillText(t,0,y); } }});
    if (n.kind === FOLDER || n.kind === FILE) { const f = nameFont(n); want.push({key:'n'+n.i, w:wide(n.name,f)+10, h:20, k, draw:g => { g.font = f; g.textAlign = 'center'; g.textBaseline = 'middle'; g.lineJoin = 'round'; g.strokeStyle = C.bg; g.lineWidth = 3.4; g.globalAlpha = .85; g.strokeText(n.name,0,0); g.globalAlpha = 1; g.fillStyle = C.name; g.fillText(n.name,0,0); }}); } }
  want.sort((a,b) => b.h*b.k-a.h*a.k); const aw = 2048; let x = 0, y = 0, row = 0;
  for (const c of want) { c.pw = Math.ceil(c.w*c.k)+4; c.ph = Math.ceil(c.h*c.k)+4; if (x+c.pw > aw) { x = 0; y += row; row = 0; } c.x = x; c.y = y; x += c.pw; row = Math.max(row,c.ph); }
  const ah = y+row, cv = document.createElement('canvas'), g = cv.getContext('2d'), put = new Map(); cv.width = aw; cv.height = ah; g.imageSmoothingQuality = 'high'; let turn = performance.now();
  for (const c of want) { if (performance.now()-turn > 8) { await rest(); if (mine !== made) return false; turn = performance.now(); } g.save(); g.beginPath(); g.rect(c.x,c.y,c.pw,c.ph); g.clip(); g.translate(c.x+c.pw/2,c.y+c.ph/2); g.scale(c.k,c.k); c.draw(g); g.restore(); put.set(c.key,[c.x/aw,c.y/ah,c.pw/c.k/2,c.ph/c.k/2,c.pw/aw,c.ph/ah]); }
  await rest(); if (mine !== made || gl.isContextLost()) return false;
  if (tex) gl.deleteTexture(tex); tex = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D,tex); gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL,true); gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,gl.RGBA,gl.UNSIGNED_BYTE,cv); gl.generateMipmap(gl.TEXTURE_2D);
  gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,gl.LINEAR_MIPMAP_LINEAR); for (const w of [gl.TEXTURE_WRAP_S,gl.TEXTURE_WRAP_T]) gl.texParameteri(gl.TEXTURE_2D,w,gl.CLAMP_TO_EDGE);
  const ani = gl.getExtension('EXT_texture_filter_anisotropic'); if (ani) gl.texParameteri(gl.TEXTURE_2D,ani.TEXTURE_MAX_ANISOTROPY_EXT,8); cv.width = cv.height = 0; cells = put; return true;
}

/* ---- gl ---- */
let PG, PN, PL, PW, wall, land, nodeV, nodeB, lineV, lineB, count; const SEG = 32, nd = new Float32Array((nodes.length*6+links.length*3+400)*12), ld = new Float32Array((links.length*2+8)*17);
function start(v,f) { const p = gl.createProgram(); for (const [t,s] of [[gl.VERTEX_SHADER,v],[gl.FRAGMENT_SHADER,f]]) { const o = gl.createShader(t); gl.shaderSource(o,s); gl.compileShader(o); gl.attachShader(p,o); } gl.linkProgram(p); return p; }
async function finish(p) { const x = gl.getExtension('KHR_parallel_shader_compile'); if (x) while (!gl.isContextLost() && !gl.getProgramParameter(p,x.COMPLETION_STATUS_KHR)) await new Promise(r => setTimeout(r,8));
  if (!gl.getProgramParameter(p,gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p) || 'Shader'); const u = {}; for (let i = 0; i < gl.getProgramParameter(p,gl.ACTIVE_UNIFORMS); i++) { const k = gl.getActiveUniform(p,i).name; u[k.replace('[0]','')] = gl.getUniformLocation(p,k); } return {p,u}; }
function vao(shape,data,sizes) { const v = gl.createVertexArray(); gl.bindVertexArray(v); gl.bindBuffer(gl.ARRAY_BUFFER,gl.createBuffer()); gl.bufferData(gl.ARRAY_BUFFER,new Float32Array(shape),gl.STATIC_DRAW); gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0,2,gl.FLOAT,false,0,0);
  const b = gl.createBuffer(), st = sizes.reduce((a,c) => a+c)*4; gl.bindBuffer(gl.ARRAY_BUFFER,b); gl.bufferData(gl.ARRAY_BUFFER,data.byteLength,gl.DYNAMIC_DRAW); let o = 0; sizes.forEach((s,i) => { gl.enableVertexAttribArray(i+1); gl.vertexAttribPointer(i+1,s,gl.FLOAT,false,st,o); gl.vertexAttribDivisor(i+1,1); o += s*4; }); return [v,b]; }
async function build() {
  const p = [start(LAND_V,LAND_F), start(NODE_V,NODE_F), start(LINE_V,LINE_F), start(WALL_V,WALL_F)]; [PG,PN,PL,PW] = [await finish(p[0]), await finish(p[1]), await finish(p[2]), await finish(p[3])];
  wall = gl.createVertexArray(); gl.bindVertexArray(wall); gl.bindBuffer(gl.ARRAY_BUFFER,gl.createBuffer()); gl.bufferData(gl.ARRAY_BUFFER,new Float32Array(Array.from({length:241},(_,i) => [i/240*2*Math.PI,0,i/240*2*Math.PI,1]).flat()),gl.STATIC_DRAW); gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0,2,gl.FLOAT,false,0,0);
  [nodeV,nodeB] = vao([-1,-1,1,-1,-1,1,1,1],nd,[4,4,4]); [lineV,lineB] = vao(Array.from({length:SEG+1},(_,i) => [-1,i/SEG,1,i/SEG]).flat(),ld,[3,3,3,3,3,2]);
  land = null; gl.enable(gl.BLEND); gl.blendFunc(gl.ONE,gl.ONE_MINUS_SRC_ALPHA);
}
/* rows go from the horizon to the reader, so nearer hills cover farther ones without a depth buffer */
function grid() { const nx = Math.min(260,Math.ceil(vw/7)), ny = Math.min(200,Math.ceil(vh/6)), v = new Float32Array((nx+1)*(ny+1)*2), x = new Uint16Array(nx*ny*6); let o = 0;
  for (let j = 0; j <= ny; j++) for (let i = 0; i <= nx; i++) { v[o++] = i/nx; v[o++] = 1-j/ny; } o = 0;
  for (let j = 0; j < ny; j++) for (let i = 0; i < nx; i++) { const a = j*(nx+1)+i, b = a+nx+1; x.set([a,b,a+1,a+1,b,b+1],o); o += 6; }
  if (land) { gl.deleteVertexArray(land.v); land.b.forEach(b => gl.deleteBuffer(b)); } land = {v:gl.createVertexArray(), b:[gl.createBuffer(),gl.createBuffer()]}; gl.bindVertexArray(land.v); gl.bindBuffer(gl.ARRAY_BUFFER,land.b[0]); gl.bufferData(gl.ARRAY_BUFFER,v,gl.STATIC_DRAW); gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0,2,gl.FLOAT,false,0,0); gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER,land.b[1]); gl.bufferData(gl.ELEMENT_ARRAY_BUFFER,x,gl.STATIC_DRAW); count = o; }

/* the part of the screen the ground covers: all of it, then only its own piece, so the same grid draws finer lines */
function span() { const all = [-1.36,-1.48,1.36,1.12]; if (whole < 1) return all; const x = [], y = []; for (let i = 0; i < 48; i++) { const a = i/24*Math.PI, c = Math.cos(a), s = Math.sin(a), r = UNIT/Math.cbrt(Math.abs(c)**3+Math.abs(s)**3); for (const h of [-90,90]) { const q = project([MID[0]+RIM[0]*c*r,MID[1]+RIM[1]*s*r,FLOOR+h]); x.push(q[0]/vw*2-1); y.push(1-q[1]/vh*2); } }
  return [Math.max(all[0],Math.min(...x)),Math.max(all[1],Math.min(...y)),Math.min(all[2],Math.max(...x)),Math.min(all[3],Math.max(...y))]; }

/* the figures beside the pile: the old height keeps its own, the others come down with the sheets that are left. On a phone the percentage stands between them */
const [WAS,IS] = document.querySelectorAll('.pile > *'), BIG = document.querySelector('.big'); let tag = null;
function label(v,shed,ends,level) { const [all,few] = SHEETS, x = Math.max(...ends.map(e => e[0]))+tag.gap, left = Math.round(mix(all,few,shed)), low = Math.max(...ends.map(e => e[1])), top = Math.min(...ends.map(e => e[1]));
  WAS.style.opacity = v; WAS.style.transform = `translate(${x}px,${top}px)`; const y = tall.matches ? low-tag.h : Math.min(level((left-1)*end.sheet),low-tag.h), on = step(.3,.5,shed); IS.style.opacity = v*on; IS.style.transform = `translate(${x}px,${Math.max(y,top+tag.was+8)}px)`; if (BIG) BIG.style.opacity = on; if (BIG) BIG.style.transform = tall.matches ? `translate(${x}px,${(top+tag.was+low-tag.h-tag.big)/2}px)` : ''; }
/* ---- one frame ---- */
const add = (o,a,p,x,y) => { for (let i = 0; i < 3; i++) ld[o+i] = p[i]+view.X[i]*x+view.Y[i]*y; };
/* a link leaves from the edge of its card, whichever way the camera is turned */
function edge(o,n,dx,dy) { const X = view.X, Y = view.Y, x = dx*X[0]+dy*X[1], y = dx*Y[0]+dy*Y[1], z = 1+n.grow, w = n.w/2*z+5, h = n.h/2*z+5, s = Math.min(w/(Math.abs(x)||.01),h/(Math.abs(y)||.01),1); add(o,0,n.p,x*s,y*s-(y < 0 && n.kind === FILE && (n.named || n.say > .5) && h/Math.abs(y||.01) <= w/Math.abs(x||.01) ? 15 : 0)); }
function draw(dt) {
  const still = calm.matches, k = still ? 1 : 1-Math.exp(-dt*9), p = now, told = step(.54,.66,p), shed = step(.76,.97,p); whole = step(.38,.63,p); FLOOR = mix(LOW,-75,whole); look(p);
  const lit = !told && hover ? new Set([hover, ...near(hover).flatMap(e => [e.a,e.b])]) : null;
  for (const n of nodes) { const on = !lit || lit.has(n); n.l += ((on ? 1 : .25)-n.l)*k; n.big += ((n === hover && !told ? 1 : 0)-n.big)*k; n.say += ((n.named && (n.kind === FOLDER || !told) || (lit && on) ? 1 : 0)-n.say)*k; n.hot *= still ? 0 : Math.exp(-dt*1.1); n.grow = whole*(n === HUB ? end.core : end.grow);
    const a = clock*.6+n.phase; n.p[0] = mix(n.x,n.to[0],whole); n.p[1] = mix(n.y,n.to[1],whole); n.p[2] = mix(n.z,n.to[2],whole)+Math.sin(a)*5*(1-.8*view.t)+n.big*8; n.v = n.keep ? 1 : 1-step(.12,.5,whole); }
  agents.forEach((n,i) => { n.v = step(.6+.03*i,.68+.03*i,p); n.g = step(.64+.03*i,.8+.03*i,p); n.p = [n.x,n.y,n.z]; });
  for (const n of nodes) if (n.host) { const [h,x,y] = n.host, s = 1+h.big*.1+h.hot*.06+h.grow; for (let i = 0; i < 3; i++) n.p[i] = h.p[i]+view.X[i]*x*s+view.Y[i]*y*s+view.R[2][i]*3; n.l = Math.max(n.l,h.l*.999); n.v = h.v; }
  let ln = 0, nn = 0; const dots = [], line = (e,w,tone,a,g0,g1) => { const o = ln++*17; add(o+3,0,e.a.p,0,0); ld[o+3] += e.o[2]; ld[o+4] += e.o[3]; add(o+6,0,e.b.p,0,0); ld[o+6] += e.o[4]; ld[o+7] += e.o[5];
    if (e.kind === 3) { edge(o,e.a,e.o[2],e.o[3]); edge(o+9,e.b,e.o[4],e.o[5]); } else { add(o,0,e.a.p,0,0); add(o+9,0,e.b.p,0,0); } ld.set([w,tone,a,g0,g1],o+12); return o; };
  const spot = (o,a,s) => dots.push([ld[o],ld[o+1],ld[o+2],s,a]);
  for (const e of links) { const both = Math.min(e.a.l,e.b.l)*Math.min(e.a.v,e.b.v), seen = Math.min(e.a.v,e.b.v); if (e.rest) { const o = line(e, e.kind === 0 ? clamp(e.w,2.6,6) : e.kind === 3 ? clamp(e.w,1.2,2.6) : 1.35, e.kind === 3 ? .82 : e.kind === 0 ? .04 : .1, (.14+.86*both)*seen*(e.kind === 3 ? 1-.45*told : .9), 0, 1); if (e.kind === 3) { const a = (.14+.86*both)*(1-.45*told)*seen; spot(o,a,.3); spot(o+9,a,.3); } } }
  /* what lights up is drawn again from the card it leaves: under the pointer, with the news, and while the page tells its story */
  for (const e of links) { const mine = hover && !told && (e.a === hover || e.b === hover) && e.kind; if (mine && !e.held) { e.from = e.a === hover ? 0 : 1; e.g = 0; } e.held = mine;
    if (mine) { e.g += (1-e.g)*(still ? 1 : 1-Math.exp(-dt*7)); e.heat = 1; } else if (e.run) { e.g = Math.min(1,e.g+dt/.75); e.heat = 1; if (e.g >= 1) e.run = 0; } else e.heat *= still ? 0 : Math.exp(-dt*1.5);
    if (e.heat < .01 || e.g < .002) continue; const s = e.g < 1 ? 1-(1-e.g)*(1-e.g) : 1, o = line(e, e.kind === 3 ? Math.max(2.2,e.w) : 1.8, 1, e.heat, e.from ? 1-s : 0, e.from ? 1 : s);
    const q = e.from ? 1-s : s, u = 1-q; if (s < 1) dots.push([0,1,2].map(i => u*u*u*ld[o+i]+3*u*u*q*ld[o+3+i]+3*u*q*q*ld[o+6+i]+q*q*q*ld[o+9+i]).concat(.62,e.heat)); if (e.kind === 3) { spot(o+(e.from ? 9 : 0),e.heat,.36); if (s === 1) spot(o+(e.from ? 0 : 9),e.heat,.36); } }
  /* each agent's line is plugged into the edge of the piece; notes go in and come out along it as the page moves */
  const riders = []; agents.forEach((n,k) => { if (n.g < .001) return; const o = ln++*17, d = [0,1,2].map(i => n.to[i]-n.p[i]); for (let i = 0; i < 3; i++) { ld[o+i] = n.p[i]; ld[o+3+i] = n.p[i]+d[i]*.35; ld[o+6+i] = n.p[i]+d[i]*.7; ld[o+9+i] = n.to[i]; } ld.set([5*end.size,1,n.v,0,n.g],o+12);
    if (n.g > .99) { spot(o+9,1,.62*end.size); const t = k%2 ? mix(.95,.7,step(.8,1,p)) : mix(.6,.76,step(.8,1,p)); riders.push([0,1,2].map(i => n.p[i]+d[i]*t)); } });
  const put = (x,y,z,s,c,b,a) => { nd.set([x,y,z,s,c[0],c[1],c[2],c[3],b,a,c[4],c[5]],nn++*12); }, dot = cells.get('dot'), shade = cells.get('shade'); for (const n of nodes) if (n.kind !== CHAT) put(n.p[0]+8,n.p[1]-6,height((n.p[0]+8)/UNIT,(n.p[1]-6)/UNIT)+4,Math.max(n.w,38)/40*1.15,shade,1,(theme === 'dark' ? .5 : .17)*(.25+.75*n.l)*n.v); const mid = nn; for (const d of dots) put(d[0],d[1],d[2],d[3],dot,1,d[4]);  const flat2 = nn;
  /* the pile an agent starts with: the sheets it no longer needs lift off and leave their outline, so both heights can be compared */
  { const n = agents[0], [c,s] = view.end, X = n.at[0]+end.pile[0], Y = n.at[1]+end.pile[1], bx = MID[0]+X*c-Y*s, by = MID[1]+X*s+Y*c, E = view.eye, side = (E[0]-bx)*c+(E[1]-by)*s, B = view.R[2], deep = (E[0]-bx)*B[0]+(E[1]-by)*B[1]+(E[2]-FLOOR)*B[2], [all,few] = SHEETS;
    const ends = [0,(all-1)*end.sheet].map(z => { const q = side*z*B[2]/deep; return [-1,1].flatMap(a => [-1,1].map(b => { const w = 38*end.size*end.page*a+q, h = 48*end.size*end.page*b*end.depth; return project([bx+w*c-h*s,by+w*s+h*c,FLOOR+z]); })); }).flat(); label(n.v,shed,ends,z => project([bx+side*z*B[2]/deep*c,by+side*z*B[2]/deep*s,FLOOR+z])[1]); pile = [Math.min(...ends.map(e => e[0])),Math.min(...ends.map(e => e[1])),Math.max(...ends.map(e => e[0])),Math.max(...ends.map(e => e[1]))];
    if (n.v > .01) for (let i = 0; i < all; i++) { const on = i < few ? 1 : clamp(1-(shed*(all-few+14)-(all-1-i))/14,0,1), z = i*end.sheet, q = side*z*B[2]/deep+((i*37)%7-3)*.7, x = bx+q*c, y = by+q*s, k = end.size*end.page; if (on < 1) put(x,y,FLOOR+z,k,cells.get('ghost'),1,n.v*(1-on)*end.left); if (on > 0) put(x,y,FLOOR+z+(1-on)*60,k,cells.get('sheet'),1,n.v*on); } }
  const flat = nn, B = view.R[2], E = view.eye, Y = view.Y, order = nodes.concat(agents).filter(n => n.v > .01).map(n => [(n.p[0]-E[0])*B[0]+(n.p[1]-E[1])*B[1]+(n.p[2]-E[2])*B[2],n]).sort((a,b) => a[0]-b[0]);
  for (const [,n] of order) { const c = cells.get(n.i), s = 1+n.big*.1+n.hot*.06+n.grow, b = .2+.8*n.l, [x,y,z] = n.p, ring = Math.max(n.big*.55, n.hot*.85, 0);
    if (ring > .02) put(x,y,z,s,[c[0],c[1],c[2]*(1+4/n.w),c[3]*(1+4/n.h),c[4],c[5]],-2,Math.min(1,ring));
    if (n.kind !== FOLDER) put(x+view.X[0]*1.1-Y[0]*1.3,y+view.X[1]*1.1-Y[1]*1.3,z-Y[2]*1.3,s,c,-(.25+.75*n.l),n.v); put(x,y,z,s,c,b,n.v); if (n.kind === FILE && whole > 0) put(x,y,z,s,cells.get('far'+n.i),b,n.v*step(.3,.42,whole));
    const t = cells.get('n'+n.i); if (t && n.say > .01) { const d = n.kind === FOLDER ? 20*(1+n.grow) : n.kind === AGENT ? n.up*(n.h/2+(n.up < 0 ? 12 : 17.6))*s : n.h/2*s+9.5+n.grow*8; put(x-Y[0]*d,y-Y[1]*d,z-Y[2]*d,1+n.grow*(n.kind === AGENT ? .8 : 1),t,1,n.say*n.v*(.22+.78*n.l)); } }
  for (const d of riders) put(d[0],d[1],d[2],end.size*.8,cells.get('mark'),1,1);

  const M = new Float32Array([0,1,2].flatMap(i => view.R.map(r => r[i]))), bg = rgb(C.bg), common = u => { gl.uniformMatrix3fv(u.uR,false,M); gl.uniform3fv(u.uEye,view.eye); gl.uniform2fv(u.uF,view.F); gl.uniform2fv(u.uFog,view.fog); gl.uniform2fv(u.uSky,view.sky); gl.uniform1f(u.uH,canvas.height); };
  if (!land) grid(); gl.viewport(0,0,canvas.width,canvas.height); let u = PG.u;
  const open = Math.pow(1-whole,2)*30, waves = u => { gl.uniform4fv(u.uS,sources); gl.uniform4f(u.uG,5.2,1,.5,.3); gl.uniform4f(u.uPtr,ripple.x,ripple.y,ripple.on,0); gl.uniform1f(u.uT,clock); gl.uniform1f(u.uFloor,FLOOR); gl.uniform1f(u.uUnit,UNIT); gl.uniform1f(u.uRise,mix(RISE,34,whole)); gl.uniform4f(u.uRim,MID[0]/UNIT,MID[1]/UNIT,RIM[0]+open,RIM[1]+open); };
  gl.clearColor(...bg,1); gl.clear(gl.COLOR_BUFFER_BIT);
  if (whole > .5) { u = PW.u; gl.useProgram(PW.p); common(u); waves(u); gl.uniform1f(u.uDeep,80); gl.uniform1f(u.uOn,1); gl.uniform3fv(u.uTop,rgb(C.wall[0])); gl.uniform3fv(u.uLow,rgb(C.wall[1])); gl.bindVertexArray(wall); gl.drawArrays(gl.TRIANGLE_STRIP,0,482); }
  u = PG.u; gl.useProgram(PG.p); common(u); waves(u); gl.uniform3fv(u.uC,FILM); gl.uniform3fv(u.uBg,bg); gl.uniform1f(u.uDark,theme === 'dark' ? 1 : 0); gl.uniform1f(u.uPx,px); gl.uniform1f(u.uLand,.92); gl.uniform4f(u.uSpan,...span()); gl.bindVertexArray(land.v); gl.drawElements(gl.TRIANGLES,count,gl.UNSIGNED_SHORT,0);
  u = PN.u; gl.useProgram(PN.p); common(u); gl.uniform3f(u.uX,1,0,0); gl.uniform3f(u.uY,0,1,0); gl.uniform3fv(u.uBg,bg); gl.bindTexture(gl.TEXTURE_2D,tex); gl.bindVertexArray(nodeV); gl.bindBuffer(gl.ARRAY_BUFFER,nodeB); gl.bufferSubData(gl.ARRAY_BUFFER,0,nd,0,mid*12); gl.drawArraysInstanced(gl.TRIANGLE_STRIP,0,4,mid);
  u = PL.u; gl.useProgram(PL.p); common(u); gl.uniform2f(u.uRes,canvas.width,canvas.height); gl.uniform1f(u.uPx,px); gl.uniform3fv(u.uLo,rgb(C.lo)); gl.uniform3fv(u.uHi,rgb(C.hi)); gl.bindVertexArray(lineV); gl.bindBuffer(gl.ARRAY_BUFFER,lineB); gl.bufferSubData(gl.ARRAY_BUFFER,0,ld,0,ln*17); gl.drawArraysInstanced(gl.TRIANGLE_STRIP,0,SEG*2+2,ln);
  u = PN.u; gl.useProgram(PN.p); gl.bindVertexArray(nodeV); gl.bindBuffer(gl.ARRAY_BUFFER,nodeB); gl.uniform3fv(u.uSide,rgb(C.side)); gl.uniform3fv(u.uInk,rgb(C.ink));
  const run = (a,b,X,Y) => { if (b <= a) return; gl.uniform3fv(u.uX,X); gl.uniform3fv(u.uY,Y); gl.bufferSubData(gl.ARRAY_BUFFER,0,nd,a*12,(b-a)*12); gl.drawArraysInstanced(gl.TRIANGLE_STRIP,0,4,b-a); }, [c,s] = view.end;
  run(mid,flat2,view.X,view.Y); run(flat2,flat,[c,s,0],[-s*end.depth,c*end.depth,0]); run(flat,nn,view.X,view.Y);
}

/* ---- time: it moves while someone is here and rests a few seconds later ---- */
const REST = 14000, scrolled = () => clamp(scrollY/Math.max(1,document.documentElement.scrollHeight-innerHeight),0,1);
function tell() { const s = root.classList; s.toggle('off',now > .02); s.toggle('told',now > .63); }
const cost = []; let pile = [0,0,0,0]; let slow = 0, seen = 0;
function frame(t) { raf = 0; if (!ready || document.hidden || gl.isContextLost()) return; const dt = clamp((t-last)/1000,.001,.05), still = calm.matches; if (last && t-last > 24 && t-last < 120) slow++; seen++; if (seen > 40) { if (slow > 20 && cap > 1) { cap = Math.max(1,cap-.5); measure(true); } seen = slow = 0; } last = t;
  aim = still ? (scrolled() > .5 ? 1 : 0) : scrolled(); if (still) { if (aim !== now) { stage.animate({opacity:[0,1]},260); now = aim; } }
  else { const w = 13, a = now-aim, b = speed+w*a, e = Math.exp(-w*dt); now = aim+(a+b*dt)*e; speed = (speed-w*b*dt)*e; if (Math.abs(now-aim) < 2e-5 && Math.abs(speed) < 1e-4) { now = aim; speed = 0; } }
  const busy = !still && t < until; pace += ((busy ? 1 : 0)-pace)*(1-Math.exp(-dt*1.6)); if (still || pace < .004 && !busy) pace = 0; clock += dt*pace;
  const f = 1-Math.exp(-dt*4.5); lean.x += (lean.tx-lean.x)*f; lean.y += (lean.ty-lean.y)*f; ripple.on += (ripple.to-ripple.on)*f; if (still) lean.x = lean.y = ripple.on = 0;
  if (!still && now < .5) tidings(dt*pace);
  look(now); if (mouse && !still) { const g = ground(...mouse); ripple.x += (g[0]-ripple.x)*Math.min(1,f*2.4); ripple.y += (g[1]-ripple.y)*Math.min(1,f*2.4); }
  const t0 = performance.now(); draw(dt); cost.push(performance.now()-t0); if (cost.length > 400) cost.shift(); tell(); const moving = pace > 0 || busy || speed || now !== aim || Math.abs(lean.tx-lean.x)+Math.abs(lean.ty-lean.y) > .002 || t < settle; if (!still && moving || still && t < settle) wake(); else last = 0; }
let settle = 0;
function wake() { if (!raf && ready) raf = requestAnimationFrame(frame); }
function stir() { until = performance.now()+REST; settle = performance.now()+600; wake(); }
function tidings(dt) { news.t += dt; const c = NEWS[news.c]; if (news.i < 0) { if (news.t > 0) { news.i = 0; news.t = 0; c[0].hot = 1; } return; } if (news.t < .55) return;
  if (news.i < c.length-1) { const a = c[news.i], b = c[news.i+1], e = tie(a,b); if (e && !e.lap) { e.from = e.a === a ? 0 : 1; e.g = 0; e.run = 1; e.lap = 1; } if (news.t > 1.25) { if (e) e.lap = 0; b.hot = 1; news.i++; news.t = 0; } } else if (news.t > 2.6) { news = {c:(news.c+1)%NEWS.length, i:-1, t:-1}; } }
function measure(force) { const w = stage.clientWidth || 1, h = stage.clientHeight || 1, r = Math.min(devicePixelRatio || 1,cap,Math.sqrt(9e6/(w*h))); if (!force && w === vw && h === vh && r === px) return; vw = w; vh = h; px = r; words = document.querySelector('.two .words').offsetHeight/h; tag = {h:IS.offsetHeight, was:WAS.offsetHeight, big:BIG ? BIG.offsetHeight : 0, gap:clamp(w*.012,10,20)}; canvas.width = Math.round(w*r); canvas.height = Math.round(h*r); if (ready) { if (land) { gl.bindVertexArray(null); } grid(); place(); draw(.001); } stir(); }

/* ---- the reader ---- */
function pick(x,y) { let best = null, z = 1e9; if (!view) return best; for (const n of nodes) { const s = project(n.p); if (s[3] < 190 || y/vh < 1-view.sky[1]+.1) continue; if (Math.abs(x-s[0]) < n.w/2*s[2]+2 && Math.abs(y-s[1]) < n.h/2*s[2]+2 && s[3] < z) { z = s[3]; best = n; } } return best && best.kind > FOLDER ? best : null; }
addEventListener('pointermove', e => { if (e.pointerType === 'touch') return; mouse = [e.clientX,e.clientY]; lean.tx = e.clientX/vw*2-1; lean.ty = e.clientY/vh*2-1; ripple.to = 1; const n = now < .5 && !e.target.closest?.('a,button,h1,#how') ? pick(...mouse) : null; if (n !== hover) hover = n; stir(); }, {passive:true});
document.addEventListener('pointerleave', () => { mouse = hover = null; lean.tx = lean.ty = ripple.to = 0; stir(); });
addEventListener('pointerup', e => { if (e.pointerType === 'touch') { const n = now < .5 && !e.target.closest?.('a,button,#how') ? pick(e.clientX,e.clientY) : null; hover = n === hover ? null : n; stir(); } }, {passive:true});
addEventListener('scroll', () => { if (hover && now > .5) hover = null; stir(); }, {passive:true});
document.querySelector('.two').addEventListener('focusin', () => { if (now < .63) scrollTo(0,document.documentElement.scrollHeight); });
document.addEventListener('visibilitychange', () => { if (!document.hidden) { last = 0; stir(); } });
night.addEventListener('change', async () => { if (ready && await atlas()) { draw(.001); stir(); } }); calm.addEventListener('change', stir);
canvas.addEventListener('webglcontextlost', e => { e.preventDefault(); ready = false; root.classList.remove('live'); });
canvas.addEventListener('webglcontextrestored', () => { tex = null; go(); });

async function go() {
  try { const b = build(); await rest(); const a = await atlas(); await b; if (!a) return; measure(); place(); await rest();
    now = calm.matches ? (scrolled() > .5 ? 1 : 0) : scrolled(); look(now); for (let i = 0; i < 2; i++) draw(9); ready = true; canvas.setAttribute('aria-hidden','true'); if (!canvas.isConnected) stage.append(canvas); await rest(); tell(); root.classList.add('live'); last = 0; stir();
  } catch (e) { console.error(e); flat(); }
}
/* the tools and checks place the scene exactly */
window.memorieScene = {cost, pick:(x,y) => pick(x,y)?.name, get at() { return now; }, sheets:SHEETS, get pile() { return pile; }, cast:() => { const box = (n,name = n.name) => { const z = 1+n.grow, [x,y,k] = project(n.p), w = n.w/2*z*k, h = n.h/2*z*k; return {name, box:[x-w,y-h,x+w,y+h]}; }, names = agents.map(n => { const s = 1+n.grow, [x,y,k] = project(n.p), Y = y+n.up*(n.h/2+(n.up < 0 ? 12 : 17.6))*s*k, z = (1+n.grow*.8)*k; return {name:n.name+' label', box:[x-n.name.length*3.6*z,Y-8*z,x+n.name.length*3.6*z,Y+8*z]}; }),
    all = nodes.filter(n => n.v > .5).map(n => box(n).box); return {cards:nodes.filter(n => n.v > .5 && n.kind !== CHAT).map(n => { const b = box(n), z = (1+n.grow)*project(n.p)[2]; if (n.kind === FOLDER) { const x = (b.box[0]+b.box[2])/2, y = (b.box[1]+b.box[3])/2, w = Math.max(20,wide(n.name,nameFont(n))/2)*z; b.box = [x-w,y-20*z,x+w,y+27*z]; } if (n.err) { b.box[0] -= 8*z; b.box[1] -= 8*z; } return b; }), things:[...agents.map(n => box(n)), ...names, {name:'pile', box:pile}], map:[0,1,2,3].map(i => Math[i < 2 ? 'min' : 'max'](...all.map(b => b[i])))}; }, get awake() { return !!raf; }, still(p) { ready = false; cancelAnimationFrame(raf); raf = 0; clock = 40; lean.x = lean.y = ripple.on = 0; hover = null; now = p; for (const n of nodes) n.hot = 0; for (const e of links) e.heat = e.run = 0; for (let i = 0; i < 40; i++) draw(.05); tell(); }};
addEventListener('resize', () => ready && measure());
go();
})();
