/* Memorie Home. A greeting, a search, what the memory has saved and the projects, in one column.
   Every card holds one project's own graph (root, folders, files and the links between files) floating in 3D
   inside interference light: each folder sends out a slow wave, and where the waves meet they draw fine
   contour lines coloured by phase, as a soap film does.
   The same kind of lines runs under the page, fills the letters of the greeting and lights the search.
   One WebGL2 canvas lies under the page and draws every card through its own viewport.
   window.MemorieAir is the same light on its own, to put behind any other view. */
(function () {
  'use strict';

  var WIND = `
  uniform float uT; uniform mat4 uM; uniform vec3 uEye; uniform vec2 uRes; uniform vec2 uFog;
  vec3 drift(vec3 p){
    return p + vec3(sin(uT*.31 + p.y*1.1 + p.z)*.05, sin(uT*.47 + p.x*.9 + p.z*.7)*.075, cos(uT*.37 + p.x*.8)*.08);
  }
  float fog(vec3 p){ return smoothstep(uFog.x, uFog.y, distance(p, uEye)); }`;

  var AIR_V = `#version 300 es
  layout(location=0) in vec2 aV; void main(){ gl_Position = vec4(aV,0.,1.); }`;
  /* uS: sources (x, y, phase, strength). uG: wave number, stretch, tilt, twist. */
  var AIR_F = `#version 300 es
  precision highp float; out vec4 o;
  uniform vec2 uOrg, uRes, uLean; uniform float uT, uDark, uFoot, uPx, uUnit, uRound; uniform vec4 uS[12], uG; uniform int uN; uniform vec3 uPtr, uC[4], uBase;
  vec3 film(float x){
    x = fract(x)*4.; int i = int(x); float f = x-float(i); f = f*f*(3.-2.*f);
    return mix(uC[i], uC[(i+1)&3], f);
  }
  /* one hairline per whole number of f, always the same width, dissolving before it could shimmer */
  float hair(float f, float w){
    float g = length(vec2(dFdx(f),dFdy(f))) + 1e-5, d = abs(fract(f-.5)-.5)/g;
    float a = clamp(w*.5+.5-d,0.,1.);
    return mix(a, min(w*g,1.), smoothstep(.22,.42,g));
  }
  void main(){
    vec2 p = ((gl_FragCoord.xy-uOrg)*2.-uRes)/uUnit, q = p + uLean*.35;
    q += .13*vec2(sin(q.y*1.9+uT*.17+uG.w), sin(q.x*1.4-uT*.13));
    float c = cos(uG.z), s = sin(uG.z), a = dot(q,vec2(c,s))*.75, b = dot(q+uLean*.5,vec2(c,s))*.9, calm = 0.;
    for (int i=0;i<uN;i++){
      vec4 S = uS[i]; vec2 v = q-S.xy; v = mat2(c,-s,s,c)*v; v.x *= uG.y;
      float d = sqrt(dot(v,v)+.05), e = S.w*exp(-d*.75), h = d*uG.x-uT*.42+S.z + uG.w*v.y;
      a += e*sin(h); b += e*sin(h*1.06+.7);
      vec2 n = p-S.xy; calm += S.w*exp(-dot(n,n)*9.);
    }
    vec2 m = p-uPtr.xy; float md = length(m);
    float mine = uPtr.z*sin(md*8.-uT*2.4)*exp(-md*2.1)*.32; a += mine; b += mine*.8;
    calm = min(calm*1.1,1.);
    float px = 1./uPx;
    vec2 ga = vec2(dFdx(a),dFdy(a))*uUnit*.5;
    float fold = clamp(dot(ga,normalize(vec2(.5,.8)))*.16+.5,0.,1.); fold = fold*fold*(3.-2.*fold);
    float l1 = hair(a*18.,.9*uPx), l2 = hair(b*18.,.7*uPx);
    vec3 k1 = film(a*.34+p.x*.1+uT*.012), k2 = film(b*.34+.22-p.y*.1+uT*.012);
    float quiet = 1.-.72*calm, foot = smoothstep(uFoot*.45,uFoot*1.5,(gl_FragCoord.y-uOrg.y)/uRes.y);
    if (uFoot < .001) foot = 1.;
    quiet *= mix(.1,1.,foot);
    vec3 z;
    if (uDark > .5) {
      z = uBase + k1*k1*(.05+.42*fold*fold)*mix(.18,1.,quiet);
      z += (k1*l1*(.16+.8*fold) + k2*l2*(.1+.3*(1.-fold)))*quiet;
      z = z/(1.+max(max(z.r,z.g),z.b)*.18);
    } else {
      z = mix(uBase, mix(vec3(1.),k1,.5), (.08+.5*fold*fold)*mix(.2,1.,quiet));
      z = mix(z, k1*.72, l1*(.2+.65*fold)*quiet);
      z = mix(z, k2*.8, l2*(.12+.3*(1.-fold))*quiet);
    }
    vec2 k = abs(gl_FragCoord.xy-uOrg-uRes*.5)-uRes*.5+uRound;
    o = vec4(z, uRound > 0. ? clamp(.5-(length(max(k,0.))+min(max(k.x,k.y),0.)-uRound),0.,1.) : 1.);
  }`;
  /* The page's own landscape. uOrigin: top centre of the page. uMore, by mode:
     0 the page (half width of the column, top and foot of the calm part), 1 the greeting (entry 0-1, width of the text),
     2 the search field (half width, half height, light, corner). */
  var LAND_F = `#version 300 es
  precision highp float; out vec4 o;
  uniform int uMode; uniform vec2 uOrigin; uniform float uPx, uT, uDark; uniform vec4 uBox, uMore; uniform vec3 uC[4], uInk, uPtr; uniform sampler2D uText;
  vec3 film(float x){ x = fract(x)*4.; int i = int(x); float f = x-float(i); f = f*f*(3.-2.*f); return mix(uC[i], uC[(i+1)&3], f); }
  float height(vec2 p){
    vec2 q = p + .32*vec2(sin(p.y*1.5+uT*.17), sin(p.x*1.2-uT*.13));
    return .5*sin(q.x*1.35+q.y*.8+uT*.10) + .42*sin(q.y*1.9-q.x*.7-uT*.08) + .34*sin(length(q-vec2(1.9,2.1))*2.2-uT*.16) + .3*sin(length(q+vec2(2.2,-.6))*1.9+uT*.12);
  }
  void main(){
    vec2 at = vec2(gl_FragCoord.x-uOrigin.x, uOrigin.y-gl_FragCoord.y)/uPx, d = at-uPtr.xy; float r = length(d);
    float h = height(at/300.) + uPtr.z*.10*exp(-r*r/16000.);
    if (uMode == 0) {
      float f = h*11., g = length(vec2(dFdx(f),dFdy(f)))+1e-5, line = clamp(.95-abs(fract(f-.5)-.5)/g, 0., 1.);
      /* it keeps clear of the words */
      vec2 k = vec2(at.x/(uMore.x*.86), (at.y-(uMore.y+uMore.z)*.5)/((uMore.z-uMore.y)*.62));
      float clear = smoothstep(.55, 1.5, length(k));
      vec3 c = film(h*.28+at.x*.0004+uT*.01);
      o = vec4(uDark > .5 ? c : c*.8, line*clear*(uDark > .5 ? .26 : .32));
    } else if (uMode == 1) {
      vec2 u = (gl_FragCoord.xy-uBox.xy)/uBox.zw; float ink = texture(uText, vec2(u.x,1.-u.y)).a;
      if (ink < .004) discard;
      /* the lines widen until they close into solid letters, from the first letter to the last; near the pointer they open again */
      float x = clamp(at.x/uMore.y+.5, 0., 1.), s = clamp(uMore.x*1.75-x*.75, 0., 1.); s = s*s*(3.-2.*s);
      float open = uPtr.z*exp(-r*r/12000.)*step(1.,uMore.x);
      float f = h*24.+at.y*.045, g = length(vec2(dFdx(f),dFdy(f)))+1e-5, e = abs(fract(f-.5)-.5);
      float w = mix(.2, .56, s)-open*.3, line = clamp((w-e)/g+.5, 0., 1.);
      vec3 c = film(h*.6+at.x*.0011+uT*.02); c = uDark > .5 ? mix(c,vec3(1.),.18) : c*.74;
      vec3 z = mix(uInk, c, 1.-s), under = mix(uInk, c, open); float base = mix(.38, 1., s);
      o = vec4(mix(under, z, line), ink*mix(base, 1., line));
    } else {
      vec2 m = gl_FragCoord.xy-uBox.xy-uBox.zw*.5, q = abs(m)/uPx-uMore.xy+uMore.w; float b = length(max(q,0.))+min(max(q.x,q.y),0.)-uMore.w;
      if (b < -2.) discard;
      /* the field is an island: the lines follow its shore */
      float f = b/6.5+.62-(height(at/90.)*.42+.1)*smoothstep(0.,9.,b), g = length(vec2(dFdx(f),dFdy(f)))+1e-5, line = clamp(1.05-abs(fract(f-.5)-.5)/g, 0., 1.);
      line = max(line, clamp(1.6-abs(b-.6)*1.2, 0., 1.));
      vec3 c = film(h*.6+at.x*.0022+uT*.04); c = uDark > .5 ? mix(c,vec3(1.),.12) : c*.82;
      float reach = 24.*uMore.z;
      o = vec4(c, line*uMore.z*(1.-smoothstep(reach*.15, reach+1., b)));
    }
  }`;
  /* colours measured by eye from real films: oil on water, heated copper, beetle shell, titanium, tempered steel, mother of pearl */
  var FILMS = [
    [0x0f8f8c, 0xe3b04b, 0xd9583b, 0x1c5f86],
    [0xe8793a, 0xf2c879, 0x3f9d8f, 0xb8324a],
    [0x1f9d5b, 0xd6cf4a, 0x0d7f94, 0x5fc9a0],
    [0xd8407a, 0xf29a3f, 0xf1d27a, 0x2b8fa6],
    [0x2f78c4, 0x7fd0d6, 0xe6c77a, 0xc4683c],
    [0xe2685a, 0xf0c9b0, 0x59b8a4, 0x3a6ea5]
  ];
  var WAVES = [[5.2, 1, .5, .3], [6.2, .62, -.35, 0], [4.6, 1, 1.9, 1.3], [6.8, .8, 2.6, -.6], [5.6, .5, 1.2, .5], [4.2, 1.15, -.9, -1.2]];
  function family(id) {
    var all = window.MEMORIE || [];
    for (var i = 0; i < all.length; i++) if (all[i].id === id) return i % 6;
    return Math.floor(rng(String(id))() * 6);
  }

  var LINE_V = `#version 300 es
  precision highp float; ${WIND}
  layout(location=0) in vec2 aV; layout(location=1) in vec3 aA; layout(location=2) in vec3 aB; layout(location=3) in vec3 aC;
  layout(location=4) in vec3 aS; uniform vec3 uStem, uLink; uniform float uPx; out vec4 vC; out float vS; flat out float vW;
  vec4 at(float t, out vec3 p){
    p = mix(mix(aA,aC,t),mix(aC,aB,t),t);
    p = drift(p);
    return uM*vec4(p,1.);
  }
  void main(){
    vec3 p, q; vec4 c = at(aV.y,p); vec4 d = at(aV.y+.04,q);
    vec2 n = normalize((d.xy/d.w - c.xy/c.w)*uRes + 1e-5); n = vec2(-n.y,n.x);
    float w = max(aS.x*uRes.y*1.7/c.w, 1.*uPx), o = w*.5+1.;
    c.xy += n*aV.x*o*2./uRes*c.w;
    gl_Position = c; vS = aV.x*o; vW = w*.5+.5;
    vC = vec4(mix(uStem,uLink,aS.z), mix(1.,.45,fog(p))*mix(.8,1.,aS.z));
  }`;
  var LINE_F = `#version 300 es
  precision highp float; in vec4 vC; in float vS; flat in float vW; out vec4 o;
  void main(){ o = vec4(vC.rgb, vC.a*clamp(vW-abs(vS),0.,1.)); }`;

  /* pages, folders, the root and the folder names share one shape batch: aQ = error, seed, kind; aT = logo cell, or the line of a name */
  var PAGE_V = `#version 300 es
  precision highp float; ${WIND}
  layout(location=0) in vec2 aV; layout(location=1) in vec4 aP; layout(location=2) in vec3 aQ; layout(location=3) in float aT;
  uniform vec3 uR, uU; uniform float uName; out vec2 vU; out float vF; flat out float vE; flat out float vK; flat out float vT;
  void main(){
    vec3 p = drift(aP.xyz);
    float a = aQ.z < .5 ? sin(uT*.5 + aQ.y*6.28)*.04 : 0.;
    vec2 v = aV*.75*(aQ.z < .5 ? vec2(.82,1.) : aQ.z < 1.5 ? vec2(1.2,.95) : aQ.z < 2.5 ? vec2(uName,1.) : vec2(12.,1.))*aP.w;
    v = mat2(cos(a),-sin(a),sin(a),cos(a))*v;
    gl_Position = uM*vec4(p + uR*v.x + uU*v.y,1.);
    vU = aV*.75+.5; vF = fog(p); vE = aQ.x; vK = aQ.z; vT = aT;
  }`;
  var PAGE_F = `#version 300 es
  precision highp float; in vec2 vU; in float vF; flat in float vE; flat in float vK; flat in float vT; out vec4 o;
  uniform vec3 uBg, uPage, uInk, uErr, uEdge, uFolder, uRoot; uniform float uName, uNames; uniform sampler2D uLogo, uTitle, uLabel;
  float box(vec2 p, vec2 c, vec2 h, float r){ vec2 d = abs(p-c)-h+r; return length(max(d,0.))+min(max(d.x,d.y),0.)-r; }
  void main(){
    vec3 c; float d, e;
    if (vK > 2.5) {
      if (abs(vU.y-.5) > .5) discard;
      vec4 l = texture(uLabel, vec2(vU.x,(vT+1.-vU.y)/uNames), -.6);
      o = vec4(mix(uBg, uInk, l.r/max(l.a,.01)), l.a); return;
    }
    if (vK > 1.5) {
      vec2 k = vec2(uName,1.); e = fwidth(vU.y); d = box(vU*k, .5*k, .5*k, .24);
      c = mix(uRoot, uBg, texture(uTitle, vec2(vU.x,1.-vU.y), -.6).a);
    } else if (vK > .5) {
      vec2 u = vU*vec2(1.2,1.); e = fwidth(u.y);
      float back = min(box(u,vec2(.6,.5),vec2(.56,.36),.07), box(u,vec2(.3,.8),vec2(.26,.14),.07)), front = box(u,vec2(.6,.4),vec2(.6,.33),.08);
      d = min(back,front);
      c = mix(uFolder, uFolder*.62, clamp(.5+front/e,0.,1.));
      c = mix(c, min(uFolder*1.22,vec3(1.)), clamp(.5-(abs(front+e)-e*.5)/e,0.,1.)*step(.6,vU.y));
    } else {
      vec2 u = vU*vec2(.82,1.); e = fwidth(u.y);
      float fold = (u.x+u.y-1.58)*.7071;
      d = max(box(u,vec2(.41,.5),vec2(.41,.5),.07), fold);
      c = mix(uPage, uEdge, clamp(.5+(d+e*1.1)/e,0.,1.));
      float flap = max(fold, max(.58-u.x, .76-u.y));
      c = mix(c, uEdge, clamp(.5-flap/e,0.,1.));
      vec2 g = (u-vec2(.41,.43))/.6;
      vec2 cell = vec2(mod(vT,8.), floor(vT/8.)), t = (cell + vec2(.5+g.x*.8125,.5-g.y*.8125))/vec2(8.,5.);
      vec4 l = texture(uLogo, t, -.7);
      if (max(abs(g.x),abs(g.y)) < .56) c = c*(1.-l.a) + l.rgb;
    }
    if (vE > .5) {
      float k = length((vU-vec2(.95,.05))*vec2(.82,1.));
      d = min(d, k-.25); c = mix(c, mix(uErr, uBg, clamp(.5+(k-.185)/e,0.,1.)), clamp(.5-(k-.25)/e,0.,1.));
    }
    float cover = clamp(.5 - d/e, 0., 1.);
    o = vec4(mix(c,uBg,vF*.35), cover);
  }`;

  var THEMES = {
    dark: { bg: 0x0c0e10, stem: 0xa9adb0, link: 0xffffff, page: 0x202326, ink: 0xf0f0f0, edge: 0x8d9398, folder: 0xc9cdd0, root: 0xffffff, err: 0xff6a5c },
    light: { bg: 0xffffff, stem: 0x70767b, link: 0x15181a, page: 0xffffff, ink: 0x1b1b1b, edge: 0x6d747a, folder: 0x596067, root: 0x15181a, err: 0xd22f22 }
  };
  function rgb(h) { return [(h >> 16 & 255) / 255, (h >> 8 & 255) / 255, (h & 255) / 255]; }

  function rng(s) {
    var h = 2166136261;
    for (var i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619);
    return function () {
      h = h + 0x6D2B79F5 | 0;
      var t = Math.imul(h ^ h >>> 15, 1 | h);
      t = t + Math.imul(t ^ t >>> 7, 61 | t) ^ t;
      return ((t ^ t >>> 14) >>> 0) / 4294967296;
    };
  }

  /* files and folders of a project, from the shared map data; a larger card takes more of them */
  function read(project, most, folders) {
    var format = window.MemorieFormat, src = (window.MEMORIE || []).find(function (p) { return p.id === project.id; });
    return format.pick(format.read(src && src.raw).files, most, folders).files.map(function (f) {
      return { dir: f.dir, base: f.name, name: f.name, path: f.path, w: f.w, weight: f.w || 1, times: f.times || 1, links: f.refs, bad: f.err > 0 };
    }).sort(function (a, b) { return b.weight - a.weight; });
  }

  /* the project's graph laid out for a card of w x h CSS pixels, the lowest `foot` of them kept for the caption.
     One unit of the scene is `unit` pixels, so pages keep their size on screen and a larger card shows more. */
  var LABEL = 17;
  function grow(project, w, h, foot) {
    var area = w * (h - foot), r = rng(project.id || project.name), named = area > 100000, small = Math.max(.76, Math.min(1, area / 130000));
    var files = read(project, Math.round(Math.max(20, Math.min(96, area / 3000))), Math.round(Math.max(5, Math.min(24, area / 9000))));
    var find = window.MemorieFormat.finder(files), shared = window.MemorieFormat.shared, hubs = [], by = Object.create(null), i, j, n;
    function hub(d) {
      if (by[d]) return by[d];
      var up = d === '' ? null : hub(d.lastIndexOf('/') < 0 ? '' : d.slice(0, d.lastIndexOf('/')));
      var h = by[d] = { key: d + '/', name: d.slice(d.lastIndexOf('/') + 1), up: up, files: [], kids: [], busy: 0, x: 0, y: 0 };
      if (up) up.kids.push(h);
      hubs.push(h); return h;
    }
    hub('');
    files.forEach(function (f) { var h = hub(f.dir); h.files.push(f); h.busy += f.times; });
    /* the heaviest files stand for the folder; files with errors always stay */
    var room = Math.max(3, Math.round(area / 5000 / hubs.length)), most = 1, count = 0;
    hubs.forEach(function (h) {
      most = Math.max(most, h.busy);
      h.files.sort(function (a, b) { return b.bad - a.bad || (b.path === shared) - (a.path === shared) || b.weight - a.weight; });
      h.files = h.files.slice(0, Math.min(room, 12)); count += h.files.length;
    });
    var unit = Math.max(38, Math.min(92, Math.sqrt(area / ((count + hubs.length * 1.5) * 2.1)))), side = 24 / unit;
    var W = w / 2 / unit - side, H = (h - foot) / 2 / unit - side * .8, lift = foot / 2 / unit, dist = h / 2 / unit / .2877, share = 0;
    hubs.forEach(function (h) { h.r = 1.1 + h.files.length; share += h.r; });
    /* every folder gets ground in proportion to its files, and together they cover the card */
    hubs.forEach(function (h) { h.r = Math.min(Math.sqrt(h.r / share * W * H * 4 * .86 / Math.PI), W, H); });
    function size(h) { return h.kids.reduce(function (n, k) { return n + size(k); }, 1); }
    (function place(h, from, to, deep) {
      var all = h.kids.reduce(function (n, k) { return n + size(k); }, 0), a = from;
      h.kids.forEach(function (k) {
        var s = (to - from) * size(k) / all, m = a + s / 2, d = h.up ? .3 : .55;
        k.x = h.x + Math.cos(m) * d * W; k.y = h.y + Math.sin(m) * d * H; a += s;
        place(k, m - Math.max(s / 2, .9), m + Math.max(s / 2, .9), deep + 1);
      });
    })(hubs[0], .35, 6.633, 0);
    for (n = 0; n < 320; n++) {
      for (i = 0; i < hubs.length; i++) for (j = 0; j < i; j++) {
        var a = hubs[i], b = hubs[j], dx = a.x - b.x || .01, dy = a.y - b.y || .01, d = Math.hypot(dx, dy), gap = a.r + b.r - d;
        if (gap > 0) { gap *= .25 / d; a.x += dx * gap; a.y += dy * gap; b.x -= dx * gap; b.y -= dy * gap; }
      }
      hubs.forEach(function (h) {
        if (!h.up) { h.x = h.y = 0; return; }
        if (n < 260) { h.x += (h.up.x - h.x) * .008; h.y += (h.up.y - h.y) * .008; }
        var x = Math.max(0, W - h.r * .8), y = Math.max(0, H - h.r * .8);
        h.x = Math.max(-x, Math.min(x, h.x)); h.y = Math.max(-y, Math.min(y, h.y));
      });
    }
    var keys = Object.keys(window.MEMORIE_ICONS || {}), nodes = [], edges = [], names = [];
    hubs.forEach(function (h, i) {
      h.q = [h.x, h.y, i ? (i % 2 ? .75 : -.75) * (.6 + r() * .6) : .4]; h.kind = i ? 1 : 2; h.bad = 0; h.cell = 0;
      h.s = i ? 25 * small / unit : 26 / unit; h.w = i ? h.s * .6 : h.s * sign(project.name).width / 256; h.top = h.low = h.s / 2;
      if (i && named) {
        h.label = h.name.length > 20 ? h.name.slice(0, 19) + '\u2026' : h.name;
        h.w = Math.max(h.w, h.label.length * 3.3 / unit); h.low += LABEL / unit;
      }
      nodes.push(h);
    });
    hubs.forEach(function (h) {
      /* files take the directions that no folder line uses */
      var busy = h.kids.concat(h.up || []).map(function (k) { return Math.atan2(k.y - h.y, k.x - h.x); }), n = h.files.length, best = 0, score = -1;
      for (var t = 0; t < 24; t++) {
        var o = t / 24 * 6.2832 / Math.max(n, 1), m = 9;
        for (var f = 0; f < n; f++) busy.forEach(function (b) { m = Math.min(m, 1 - Math.cos(o + f * 6.2832 / n - b)); });
        if (m > score) { score = m; best = o; }
      }
      h.files.forEach(function (f, i) {
        var a = best + i * 6.2832 / n, R = Math.min(h.r, nodes.length < 6 ? 2.2 : 3) * (n > 6 ? (i % 2 ? .84 : .5) : .64) * (.92 + r() * .16);
        f.key = f.path; f.q = [h.x + Math.cos(a) * R, h.y + Math.sin(a) * R, h.q[2] + (r() - .5) * .5];
        f.s = (27 + Math.min(Math.sqrt(f.weight), 7) * 1.6) * small / unit; f.w = f.s * .43; f.top = f.low = f.s / 2; f.hub = h; f.kind = 0;
        f.cell = Math.max(0, keys.indexOf(window.memorieIcon ? window.memorieIcon(f.path) : '')); nodes.push(f);
      });
    });
    /* nothing may cover a logo or a name, nor leave the card: push apart whatever overlaps. */
    function settle(turns) {
      for (n = 0; n < turns; n++) {
        for (i = 0; i < nodes.length; i++) for (j = 0; j < i; j++) {
          var A = nodes[i], B = nodes[j], ex = A.q[0] - B.q[0], ey = A.q[1] - B.q[1] + (A.top - A.low - B.top + B.low) / 2;
          var ox = A.w + B.w + 11 / unit - Math.abs(ex), oy = (A.top + A.low + B.top + B.low) / 2 + 9 / unit - Math.abs(ey);
          if (ox <= 0 || oy <= 0) continue;
          var ma = A === hubs[0] ? 0 : A.hub ? 1 : .5, mb = B === hubs[0] ? 0 : B.hub ? 1 : .5, k = ox < oy ? 0 : 1, by2 = (k ? oy * (ey < 0 ? -1 : 1) : ox * (ex < 0 ? -1 : 1)) * .4 / (ma + mb);
          A.q[k] += by2 * ma; B.q[k] -= by2 * mb;
        }
        nodes.forEach(function (a) { a.q[0] = Math.max(a.w - W, Math.min(W - a.w, a.q[0])); a.q[1] = Math.max(a.low - H, Math.min(H - a.top, a.q[1])); });
      }
    }
    settle(160);
    var pull = nodes.length < 5 ? 1 : 1.7;
    /* each side reaches its edge, so the drawing fills the card whatever its shape */
    var side4 = [.01, .01, .01, .01];
    nodes.forEach(function (a) { side4 = [Math.max(side4[0], a.w - a.q[0]), Math.max(side4[1], a.q[0] + a.w), Math.max(side4[2], a.low - a.q[1]), Math.max(side4[3], a.q[1] + a.top)]; });
    nodes.forEach(function (a) {
      a.q[0] *= Math.min(pull, a.q[0] < 0 ? W / side4[0] : W / side4[1]); a.q[1] *= Math.min(pull, a.q[1] < 0 ? H / side4[2] : H / side4[3]);
    });
    settle(120);
    /* a node with no room left where it is moves to the nearest free place, on the other side of the name if need be.
       A file that fits nowhere is left out, unless it has errors: the whole project is one click away */
    function clash(a, x, y) {
      return nodes.some(function (b) { return b !== a && a.w + b.w + 6 / unit > Math.abs(x - b.q[0]) && (a.top + a.low + b.top + b.low) / 2 + 5 / unit > Math.abs(y - b.q[1] + (a.top - a.low - b.top + b.low) / 2); });
    }
    nodes.slice(1).reverse().forEach(function (a) {
      if (!clash(a, a.q[0], a.q[1])) return;
      var best = null, far = 1e9, sx = (W - a.w) / 20, sy = (2 * H - a.top - a.low) / 24;
      for (i = 0; i <= 40; i++) for (j = 0; j <= 24; j++) {
        var x = a.w - W + i * sx, y = a.low - H + j * sy, d = Math.hypot(x - a.q[0], y - a.q[1]);
        if (d < far && !clash(a, x, y)) { far = d; best = [x, y]; }
      }
      if (best) { a.q[0] = best[0]; a.q[1] = best[1]; } else if (a.hub && !a.bad) { nodes.splice(nodes.indexOf(a), 1); a.q = null; }
    });
    /* depth must not carry anything over the edge either */
    nodes.forEach(function (a) { a.q[2] -= a.q[1] * .08; var k = (dist - a.q[2]) / dist; a.q[0] *= k; a.q[1] = (a.q[1] + lift) * k; });
    hubs.forEach(function (h) { if (h.up) edges.push([h.up, h, 2.2 / unit, 0, .1]); });
    nodes.slice().forEach(function (f) { if (f.hub) edges.push([f.hub, f, .85 / unit, 0, 0]); });
    /* the shortest links first: they say what belongs together without crossing the whole picture */
    var links = [];
    files.forEach(function (f) {
      f.links.forEach(function (l) {
        var b = find(l, f.dir);
        if (f.q && b && b.q && b !== f) links.push([Math.hypot(f.q[0] - b.q[0], f.q[1] - b.q[1]), f, b]);
      });
    });
    links.sort(function (a, b) { return a[0] - b[0]; }).slice(0, Math.round(count / 2.2)).forEach(function (l) { edges.push([l[1], l[2], .75 / unit, 1, .06]); });
    hubs.forEach(function (h) {
      if (h.label) { nodes.push({ key: h.key + ':', of: h, q: [h.q[0], h.q[1] - (h.s / 2 + (LABEL / 2 + 1) / unit), h.q[2]], s: LABEL / unit, bad: 0, kind: 3, cell: names.length }); names.push(h.label); }
    });
    nodes.forEach(function (a) { a.turn = r(); a.to = a.q; });
    var marks = hubs.slice().sort(function (a, b) { return b.busy - a.busy; }).slice(0, area > 250000 ? 10 : 7).map(function (h) {
      return { of: h, phase: r() * 6.28, power: .3 + .5 * Math.sqrt(h.busy / most) };
    });
    return { w: w, h: h, unit: unit, nodes: nodes, edges: edges, names: names, marks: marks, lines: new Float32Array(edges.length * 12), sorted: new Float32Array(nodes.length * 8) };
  }
  function trace(s) {
    s.edges.forEach(function (e, i) {
      var a = e[0].q, b = e[1].q, g = e[4];
      s.lines.set([a[0], a[1], a[2], b[0], b[1], b[2], (a[0] + b[0]) / 2 + (b[1] - a[1]) * g, (a[1] + b[1]) / 2 - (b[0] - a[0]) * g, (a[2] + b[2]) / 2, e[2], e[2], e[3]], i * 12);
    });
  }

  /* equal cards in rows from the left: [columns, card width, card height] for a column of w pixels */
  var GAP = 16;
  function cells(w) {
    var cols = w >= 820 ? 3 : w >= 500 ? 2 : 1, cw = (w - GAP * (cols - 1)) / cols;
    return [cols, cw, Math.round(Math.min(310, cw * .8))];
  }

  function look(eye, to, fovy, aspect) {
    var z = [eye[0] - to[0], eye[1] - to[1], eye[2] - to[2]], l = Math.hypot(z[0], z[1], z[2]);
    z = z.map(function (v) { return v / l; });
    var x = [z[2], 0, -z[0]], m = Math.hypot(x[0], x[2]); x = [x[0] / m, 0, x[2] / m];
    var y = [z[1] * x[2] - z[2] * x[1], z[2] * x[0] - z[0] * x[2], z[0] * x[1] - z[1] * x[0]];
    var f = 1 / Math.tan(fovy / 2), n = .3, F = 200, A = (F + n) / (n - F), B = 2 * F * n / (n - F), g = f / aspect;
    function dot(a) { return -(a[0] * eye[0] + a[1] * eye[1] + a[2] * eye[2]); }
    var X = dot(x), Y = dot(y), Z = dot(z);
    return { x: x, y: y, m: new Float32Array([
      x[0] * g, y[0] * f, z[0] * A, -z[0], x[1] * g, y[1] * f, z[1] * A, -z[1],
      x[2] * g, y[2] * f, z[2] * A, -z[2], X * g, Y * f, Z * A + B, -Z]) };
  }

  function ago(m) {
    if (m < 1) return 'just now';
    if (Math.round(m) < 60) return Math.round(m) + ' min ago';
    if (Math.round(m / 60) < 24) return Math.round(m / 60) + ' h ago';
    var d = Math.round(m / 1440), n = Math.round(d / 30), y = Math.round(d / 365);
    if (d < 30) return d === 1 ? 'yesterday' : d + ' days ago';
    if (n < 12) return n === 1 ? 'a month ago' : n + ' months ago';
    return y < 2 ? 'a year ago' : y + ' years ago';
  }
  function el(tag, cls, text) {
    var e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  function send(gl, v, f) {
    var p = gl.createProgram();
    [[gl.VERTEX_SHADER, v], [gl.FRAGMENT_SHADER, f]].forEach(function (s) {
      var o = gl.createShader(s[0]); gl.shaderSource(o, s[1]); gl.compileShader(o); gl.attachShader(p, o); gl.deleteShader(o);
    });
    gl.linkProgram(p); return p;
  }
  function compile(gl, v, f, sent) {
    var p = sent || send(gl, v, f);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS) && !gl.isContextLost())
      throw new Error(gl.getProgramInfoLog(p) || gl.getAttachedShaders(p).map(function (s) { return gl.getShaderInfoLog(s); }).join());
    var u = {}, n = gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS) || 0;
    for (var i = 0; i < n; i++) { var k = gl.getActiveUniform(p, i).name; u[k] = gl.getUniformLocation(p, k); }
    return { p: p, u: u };
  }
  /* the light itself; unit = the pixels its pattern is measured in, the height by default; a = {box, px, unit, time, dark, base, kind, sources, pointer, lean, foot} */
  function light(gl, P, a) {
    var u = P.u, n = Math.min(12, a.sources.length / 4);
    gl.uniform2f(u.uOrg, a.box[0], a.box[1]); gl.uniform2f(u.uRes, a.box[2], a.box[3]); gl.uniform2fv(u.uLean, a.lean);
    gl.uniform1f(u.uT, a.time); gl.uniform1f(u.uDark, a.dark ? 1 : 0); gl.uniform1f(u.uFoot, a.foot); gl.uniform1f(u.uPx, a.px); gl.uniform1f(u.uRound, a.round || 0); gl.uniform1f(u.uUnit, a.unit || a.box[3]);
    gl.uniform1i(u.uN, n); if (n) gl.uniform4fv(u['uS[0]'], a.sources, 0, n * 4);
    gl.uniform4fv(u.uG, WAVES[a.kind]); gl.uniform3fv(u.uPtr, a.pointer); gl.uniform3fv(u.uBase, a.base);
    gl.uniform3fv(u['uC[0]'], FILMS[a.kind].map(rgb).flat());
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
  }
  function isDark(e) { var m = getComputedStyle(e).color.match(/[\d.]+/g); return !!m && +m[0] > (+m[0] > 1 ? 127 : .5); }

  /* file type logos, one 128 px cell each */
  var drawn = {};
  function logos(dark, done) {
    if (drawn[dark]) return done(drawn[dark]);
    var ready = done; done = function (c) { ready(drawn[dark] = c); };
    var set = window.MEMORIE_ICONS || {}, keys = Object.keys(set), c = document.createElement('canvas'), g = c.getContext('2d'), left = keys.length;
    c.width = 1024; c.height = 640; if (!left) done(c);
    keys.forEach(function (k, i) {
      var im = new Image(), end = function () { if (!--left) done(c); };
      im.onload = function () { g.drawImage(im, i % 8 * 128 + 12, (i >> 3) * 128 + 12, 104, 104); end(); };
      im.onerror = end;
      im.src = 'data:image/svg+xml,' + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="104" height="104" viewBox="' + set[k].box + '">' + (dark ? set[k].dark || set[k].light : set[k].light) + '</svg>');
    });
  }
  /* the project's name as its root shows it: a long one is cut, so the sign fits in the card. The caption has the rest */
  var SIGN = '600 66px -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif', pen = null;
  function sign(name) {
    if (!pen) { pen = document.createElement('canvas').getContext('2d'); pen.font = SIGN; }
    var text = String(name || ''), wide = pen.measureText(text).width, all = Array.from(text), n = all.length;
    if (wide > 570) n = Math.min(n, 80);
    while (wide > 570 && n > 1) { text = all.slice(0, --n).join('').trimEnd() + '\u2026'; wide = pen.measureText(text).width; }
    return { text: text, width: Math.ceil(wide) + 72 };
  }
  function title(name) {
    var c = document.createElement('canvas'), g = c.getContext('2d'), s = sign(name);
    c.width = s.width; c.height = 128;
    g.font = SIGN; g.textAlign = 'center'; g.textBaseline = 'middle'; g.fillText(s.text, c.width / 2, 67);
    return c;
  }
  /* what search compares: no capitals and no accents, whichever way the name on disk spells them */
  function plain(s) { return String(s || '').normalize('NFD').replace(/\p{M}/gu, '').toLowerCase(); }
  /* projects of the same name are told apart by the folder they are in, with as much of it as that takes */
  function places(projects) {
    var up = {}, out = {};
    (window.MEMORIE || []).forEach(function (p) { up[p.id] = String(p.root || '').split(/[\\/]/).filter(Boolean).slice(0, -1); });
    projects.forEach(function (p) {
      var mine = up[p.id] || [], twins = projects.filter(function (o) { return o !== p && o.name === p.name; }), n = 1;
      function end(l) { return l.slice(-n).join('/'); }
      if (!twins.length || !mine.length) return;
      while (n < mine.length && twins.some(function (o) { return end(up[o.id] || []) === end(mine); })) n++;
      out[p.id] = end(mine);
    });
    return out;
  }

  /* contexts that are done wait here with their programs: news, and coming back to a page, take one up again */
  var spare = { home: [], air: [] };
  function take(kind) { var s; while ((s = spare[kind].pop())) if (!s.gl.isContextLost()) return s; return null; }
  function park(kind, s) { if (s.gl.isContextLost()) return; if (spare[kind].length > 1) return release(s.gl); s.canvas.width = s.canvas.height = 1; spare[kind].push(s); }
  /* a context is given back once its canvas has left the page and there is nothing else to do: losing it flashes and takes time */
  function release(gl) {
    var lose = gl.getExtension('WEBGL_lose_context'), end = function () { lose.loseContext(); };
    if (lose) window.requestIdleCallback ? requestIdleCallback(end, { timeout: 2000 }) : setTimeout(end, 400);
  }
  /* folder names, one line each, white with a dark edge: the shader turns that into ink and ground */
  function labels(names) {
    var c = document.createElement('canvas'), g = c.getContext('2d');
    c.width = 480; c.height = Math.max(1, names.length) * 40;
    g.font = '500 27px -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif'; g.textAlign = 'center'; g.textBaseline = 'middle'; g.lineJoin = 'round'; g.lineWidth = 8;
    names.forEach(function (n, i) { g.strokeStyle = '#000'; g.strokeText(n, 240, i * 40 + 20, 460); g.fillStyle = '#fff'; g.fillText(n, 240, i * 40 + 20, 460); });
    return c;
  }

  var resting = 40; /* the light goes on from where the last view left it */
  var broken = false, greeted = false, left = { time: -1e9 }, counted = null;
  /* 530, 8.1K, 12K, 8.1M, 530M, 1.2B */
  function tokens(n) {
    var units = ['', 'K', 'M', 'B', 'T'], u = 0; n = Math.round(Math.abs(n) || 0);
    while (n >= (u ? 999.5 : 1000) && u < 4) { n /= 1000; u++; }
    return (u && n < 9.95 ? String(+n.toFixed(1)) : String(Math.round(n))) + units[u];
  }
  /* the part of all tokens that Memorie spared, or nothing when there is no saving to tell */
  function share(spent, saved) { return Number.isFinite(spent) && Number.isFinite(saved) && spent >= 0 && saved > 0 ? saved / (spent + saved) : 0; }
  function percent(spent, saved) {
    var p = share(spent, saved) * 100;
    return !p ? '' : p < 1 ? '<1%' : p > 99 && spent > 0 ? '99%' : Math.round(p) + '%';
  }
  /* every project counts, not only those listed now, as soon as both of its figures are known */
  function total() {
    var all = window.MEMORIE || [], known = all.filter(function (p) { return Number.isFinite(p.spent) && Number.isFinite(p.saved); });
    function sum(k) { return known.reduce(function (n, p) { return n + p[k]; }, 0); }
    var by = known.every(function (p) { return Array.isArray(p.savedBy); }) ? [0, 1, 2, 3].map(function (i) { return known.reduce(function (n, p) { return n + p.savedBy[i]; }, 0); }) : [];
    return { spent: sum('spent'), saved: sum('saved'), by: by, of: all.length, in: known.length, soon: !known.length && all.some(function (p) { return Number.isFinite(p.saved); }) };
  }
  /* the bar is every token there would have been; the part that stands out is what Memorie spared */
  function bar(spent, saved) {
    var b = el('span', 'hc-bar'), part = el('span', 'hc-part'); b.setAttribute('aria-hidden', 'true');
    part.style.width = share(spent, saved) * 100 + '%'; if (saved > 0) b.append(part);
    return { box: b, part: part };
  }
  /* from what the saving comes, the largest first; without its parts, what it is */
  function sources(by) {
    var from = ['lighter subagents', 'compacting earlier', 'shorter command outputs'].map(function (name, i) { return [by[i], name]; })
      .filter(function (s) { return s[0] > 0; }).sort(function (a, b) { return b[0] - a[0]; }).map(function (s) { return tokens(s[0]) + ' from ' + s[1]; });
    var less = [[by[0], 'heavier subagents'], [by[1], 'compacting earlier'], [by[3], 'what Memorie added']].filter(function (s) { return s[0] < 0; }).map(function (s) { return tokens(-s[0]) + ' for ' + s[1]; });
    return from.length ? from.join(', ') + (less.length ? ', minus ' + less.join(' and ') : '') : 'what Memorie avoided, minus what it added';
  }
  /* what is saved, over its part of the whole. News turn its digits like a counter; nothing moves on arriving. Pressing it
     says what counts */
  var showed = 0, OF = ' of all tokens, cached ones included';
  function tally(t) {
    var box = el('div', 'hc-saved'), was = counted, cut = percent(t.spent, t.saved), win = !!cut, said = win ? tokens(t.saved) : ''; counted = win ? said : '';
    if (!(t.spent > 0)) { box.append(el('p', 'hc-quiet', t.soon ? 'Measuring tokens' : 'No tokens measured yet')); return { box: box, go: function () {}, stop: function () {} }; }
    var old = was || '', turn = win && was !== null && was !== counted, wheels = [], line = bar(t.spent, t.saved);
    var press = el('button', 'hc-sum'), tip = el('p', 'hc-tip'), head = el('span', 'hc-line'), num = el('span', 'hc-num'); press.type = 'button';
    press.setAttribute('aria-expanded', 'false'); press.setAttribute('aria-describedby', 'hc-tip'); tip.id = 'hc-tip';
    press.setAttribute('aria-label', (win ? said + ' tokens saved, estimated, ' + cut.replace('<', 'less than ') + OF + ', ' : 'No savings yet, ') + tokens(t.spent) + ' tokens spent');
    if (win) {
      said.split('').forEach(function (ch, i) {
        if (ch < '0' || ch > '9') return void num.append(el('span', '', ch));
        var o = old[old.length - said.length + i], w = el('span', 'hc-wheel'), reel = el('span');
        reel.style.transform = 'translateY(' + -(turn ? +o || 0 : +ch) * 10 + '%)'; reel.style.transitionDelay = (said.length - i) * 18 + 'ms';
        w.append(reel); num.append(w); wheels.push([reel, ch]);
      });
      head.append(num, el('span', 'hc-unit', 'tokens saved, estimated'));
    }
    head.append(el('span', win ? 'hc-spent' : 'hc-quiet', (win ? '' : 'No savings yet, ') + tokens(t.spent) + (win ? ' spent' : ' tokens spent'))); press.append(head);
    if (win) {
      var note = el('span', 'hc-cut'); note.append(el('b', '', cut), OF); press.append(line.box, note);
      if (turn) line.part.style.width = (showed || 0) * 100 + '%';
    } else press.append(el('span', 'hc-cut', 'All tokens count, cached ones included')), box.classList.add('none');
    showed = share(t.spent, t.saved);
    tip.textContent = 'Spent is every token Claude Code processed since Memorie was installed, in the chats of these projects still on this computer. Saved is an estimate: ' + sources(t.by) + '.'
      + (t.in < t.of ? ' Counted in ' + t.in + ' of ' + t.of + ' projects; nothing is known yet of the others.' : '');
    function show(on) { press.setAttribute('aria-expanded', String(on)); }
    function away(e) { if (!box.contains(e.target)) show(false); }
    press.addEventListener('click', function () { show(press.getAttribute('aria-expanded') !== 'true'); });
    press.addEventListener('blur', function () { show(false); });
    press.addEventListener('keydown', function (e) { if (e.key === 'Escape') show(false); });
    document.addEventListener('pointerdown', away);
    box.append(press, tip);
    return {
      box: box, stop: function () { document.removeEventListener('pointerdown', away); },
      go: function () { if (!turn) return; box.offsetWidth; line.part.style.width = share(t.spent, t.saved) * 100 + '%'; wheels.forEach(function (w) { w[0].style.transform = 'translateY(' + -w[1] * 10 + '%)'; }); }
    };
  }
  /* the same for one project, at the foot of its card, only when there is a saving to tell */
  function own(src) {
    if (!src || !percent(src.spent, src.saved)) return null;
    var box = el('span', 'hc-own'), line = bar(src.spent, src.saved);
    box.append(line.box, el('span', 'hc-win', tokens(src.saved) + ' saved, ' + percent(src.spent, src.saved)), el('span', '', tokens(src.spent) + ' spent'));
    return box;
  }

  /* a graphics driver that cannot run the drawings must not take Home with it: it is shown without them */
  function mount(host, projects, opts) {
    try { return open(host, projects, opts); } catch (e) {
      if (broken) throw e;
      console.warn('Home is shown without its drawings:', e); broken = true; host.textContent = '';
      return open(host, projects, opts);
    }
  }
  function open(host, projects, opts) {
    var root = el('div', 'home-cards'), col = el('div', 'hc-col'), grid = el('ul', 'hc-grid'), had = broken ? null : take('home'), canvas = had ? had.canvas : el('canvas', 'hc-canvas'), pane = host.parentElement || host;
    var calm = matchMedia('(prefers-reduced-motion: reduce)'), first = !greeted && !calm.matches; greeted = true;
    canvas.setAttribute('aria-hidden', 'true'); opts = opts || {};
    var user = typeof window.MEMORIE_USER === 'string' ? window.MEMORIE_USER.trim() : '', hello = el('h1', 'hc-hello', user ? 'Welcome ' + user : 'Welcome');
    var field = el('label', 'hc-find'), input = el('input'), none = el('p', 'hc-none', 'No projects found'), stat = tally(total()), count = el('p', 'hc-read'), where = places(projects);
    field.innerHTML = '<svg viewBox="0 0 16 16" aria-hidden="true"><circle cx="7" cy="7" r="4.6"/><path d="m10.6 10.6 3.4 3.4"/></svg>';
    input.type = 'text'; input.placeholder = 'Search projects'; input.spellcheck = false; input.autocomplete = 'off'; input.setAttribute('aria-label', 'Search projects by name');
    field.append(input); none.hidden = true; none.setAttribute('aria-hidden', 'true'); count.setAttribute('role', 'status');
    var cards = projects.map(function (p) {
      var li = el('li'), a = el('a', 'hc-card'), view = el('div', 'hc-view'), foot = el('div', 'hc-foot'), side = el('span', 'hc-side'), name = el('span', 'hc-name', p.name), src = (window.MEMORIE || []).find(function (s) { return s.id === p.id; }), when = p.used ? p.used.minutes : p.when;
      a.href = p.href || '#';
      foot.append(name); if (where[p.id]) foot.append(el('span', 'hc-place', where[p.id]));
      foot.append(side, el('span', 'hc-when', isFinite(when) && when !== null ? ago(when) : ''));
      if (src && src.missing) side.append(el('span', 'hc-gone', 'Folder not found'));
      else if (p.errors > 0) side.append(el('span', 'hc-err', p.errors + (p.errors === 1 ? ' error' : ' errors')));
      if (p.size && !(src && src.missing)) side.append(el('span', 'hc-size', p.size));
      var row = own(src); if (row) foot.append(row);
      a.addEventListener('pointerenter', function () { a.title = name.scrollWidth > name.clientWidth ? p.name : ''; });
      a.append(view, foot); li.append(a); grid.append(li);
      return { p: p, li: li, a: a, view: view, kind: family(p.id), mx: 0, my: 0, yaw: 0, pitch: 0, near: 0, foot: row ? 78 : 54, dx: 0, dy: 0, vy: 0, vp: 0, vn: 0, ty: 0, tp: 0, tn: 0 };
    });
    col.append(hello, field, count, stat.box, none, grid); root.append(canvas, col); host.append(root);

    var W = 0, H = 0, long = 0;
    /* gives every card its place; true when the area has changed */
    function arrange() {
      var w = host.clientWidth, h = pane.clientHeight;
      if (!w || !h || w === W && h === H) return false;
      W = w; H = h; place(false); return true;
    }
    function place(glide) {
      var ox = col.offsetLeft, oy = col.offsetTop + grid.offsetTop, c3 = cells(col.clientWidth), k = 0;
      cards.forEach(function (c) {
        if (c.li.hidden) return;
        var x = Math.round(k % c3[0] * (c3[1] + GAP)), y = Math.floor(k / c3[0]) * (c3[2] + GAP), was = c.at; k++;
        c.at = [ox + x, oy + y, Math.round(c3[1]), c3[2]];
        if (glide && c.seen) { c.dx += was[0] - c.at[0]; c.dy += was[1] - c.at[1]; } else c.dx = c.dy = 0;
        c.seen = true;
        c.li.style.cssText = 'left:' + x + 'px;top:' + y + 'px;width:' + c.at[2] + 'px;height:' + c.at[3] + 'px';
        shift(c);
      });
      cards.forEach(function (c) { if (c.li.hidden) c.seen = false; });
      var tall = Math.ceil(k / c3[0]) * (c3[2] + GAP) - (k ? GAP : 0);
      grid.style.height = tall + 'px'; long = Math.max(H, oy + tall + 48); root.style.height = long + 'px';
    }
    function shift(c) { c.li.style.transform = c.dx || c.dy ? 'translate(' + c.dx.toFixed(2) + 'px,' + c.dy.toFixed(2) + 'px)' : ''; }
    function found() { return cards.filter(function (c) { return !c.li.hidden; }); }
    function filter() {
      var t = plain(input.value).split(/\s+/), n;
      cards.forEach(function (c) { var name = plain(c.p.name); c.li.hidden = !t.every(function (w) { return name.includes(w); }); });
      n = found().length; none.hidden = !!n || !cards.length;
      count.textContent = !input.value.trim() ? '' : !n ? 'No projects found' : n === 1 ? '1 project found' : n + ' projects found'; place(!calm.matches && !!gl);
    }
    input.addEventListener('input', function () { filter(); if (gl) now(); });
    input.addEventListener('keydown', function (e) {
      if (e.isComposing) return;
      if (e.key === 'Enter' && input.value.trim()) { var f = found()[0]; if (f) f.a.click(); }
      if (e.key === 'Escape' && input.value) { input.value = ''; filter(); if (gl) now(); e.stopPropagation(); }
      if (e.key === '/') e.stopPropagation();
    });
    /* new data mounts Home again: what was being typed goes on */
    var back = performance.now() - left.time < 60 ? left : null, gl = null;
    if (back) { input.value = back.text; if (back.on) { input.focus({ preventScroll: true }); input.setSelectionRange(back.at, back.at); } }
    function keep() { left = { time: performance.now(), text: input.value, on: document.activeElement === input, at: input.selectionStart, entry: gl ? entry : 1, cards: Object.fromEntries(cards.map(function (c) { return [c.p.id, { at: c.li.hidden ? null : [c.at[0] + c.dx, c.at[1] + c.dy], scene: c.scene, yaw: c.yaw, pitch: c.pitch }]; })) }; }
    if (input.value) filter();
    arrange();
    /* a scroll bar that takes room has just made the area narrower */
    arrange();
    /* the news are seen to arrive: cards slide to their new place, and a new project grows from its name */
    if (back && !calm.matches && !window.MemorieRest.still && Object.keys(back.cards).length) cards.forEach(function (c) {
      var was = back.cards[c.p.id]; if (c.li.hidden || !c.at) return;
      if (!was) { c.fresh = true; return; }
      c.was = was.scene; c.yaw = was.yaw; c.pitch = was.pitch;
      if (was.at && !broken) { c.dx = was.at[0] - c.at[0]; c.dy = was.at[1] - c.at[1]; shift(c); }
    });

    gl = broken ? null : had ? had.gl : canvas.getContext('webgl2', { antialias: false, depth: false, alpha: true, premultipliedAlpha: true, powerPreference: 'low-power' });
    if (!gl) {
      canvas.remove(); root.classList.add('flat');
      var queue = cards.slice(), turn = setTimeout(function flat() {
        var c = queue.shift(); if (!c) return;
        c.view.innerHTML = opts.flat ? opts.flat(c.p.id) : ''; turn = setTimeout(flat);
      }), sizes = new ResizeObserver(arrange); sizes.observe(pane); stat.go();
      return function () { keep(); clearTimeout(turn); sizes.disconnect(); stat.stop(); root.remove(); };
    }

    var off = [], dead = false, raf = 0, last = 0, clock = resting, shown = true, dirty = true, late = 0, prog = had && had.prog, colors, quads = had && had.quads, air = had && had.air, dark, atlas = had ? had.atlas : {}, ratio = 1, cap = opts.maxScale || 2;
    var hall = 1, from = 0, tall = 0, busy = false; /* the canvas covers the visible stretch of the mosaic and some more, and moves with it */
    var letters = null, lit = 0, ptr = [0, 0, 0], want = 0, entry = back ? back.entry : first ? 0 : 1, scheme = matchMedia('(prefers-color-scheme: dark)');
    function on(t, n, f, o) { t.addEventListener(n, f, o); off.push(function () { t.removeEventListener(n, f, o); }); }

    function buffer(data) { var b = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, b); gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW); return b; }
    function batch(shape, data, sizes) {
      var vao = gl.createVertexArray(), stride = sizes.reduce(function (a, b) { return a + b; }), o = 0;
      gl.bindVertexArray(vao);
      gl.bindBuffer(gl.ARRAY_BUFFER, shape.b); gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
      var b = buffer(data);
      sizes.forEach(function (s, i) {
        gl.enableVertexAttribArray(i + 1); gl.vertexAttribPointer(i + 1, s, gl.FLOAT, false, stride * 4, o * 4);
        gl.vertexAttribDivisor(i + 1, 1); o += s;
      });
      gl.bindVertexArray(null);
      return { vao: vao, b: b, n: data.length / stride, v: shape.n };
    }
    function texture(image) {
      var t = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, t); gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, image); gl.generateMipmap(gl.TEXTURE_2D);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
      return t;
    }
    function strip(k) {
      var v = [];
      for (var i = 0; i <= k; i++) v.push(-1, i / k, 1, i / k);
      return { b: buffer(new Float32Array(v)), n: v.length / 2 };
    }
    function build() {
      letters = null; if (prog) return;
      /* all four are sent before the first is asked for, so the driver can work on them side by side */
      var sent = [[AIR_V, AIR_F], [LINE_V, LINE_F], [PAGE_V, PAGE_F], [AIR_V, LAND_F]].map(function (s) { return send(gl, s[0], s[1]); });
      prog = { air: compile(gl, '', '', sent[0]), line: compile(gl, '', '', sent[1]), page: compile(gl, '', '', sent[2]), land: compile(gl, '', '', sent[3]) };
      quads = { line: strip(10), page: { b: buffer(new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1])), n: 4 } };
      cards.forEach(function (c) { c.lines = c.pages = c.title = c.labels = null; });
      air = gl.createVertexArray(); gl.bindVertexArray(air); gl.bindBuffer(gl.ARRAY_BUFFER, quads.page.b); gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
      gl.enable(gl.SCISSOR_TEST); gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    }
    function unload(c) {
      [c.lines, c.pages].forEach(function (b) { if (b) { gl.deleteVertexArray(b.vao); gl.deleteBuffer(b.b); } });
      if (c.labels) gl.deleteTexture(c.labels);
      c.lines = c.pages = c.labels = null;
    }
    /* a tile is laid out when it is first seen and again when its shape has changed; what was there glides to its new place */
    function prepare(c) {
      var w = c.at[2], h = c.at[3], old = c.scene || c.was; c.was = null;
      if (!c.scene || !late && (old.w !== w || old.h !== h)) {
        var s = grow(c.p, w, h, c.foot);
        if (old && !calm.matches) {
          var was = {}, k = old.unit / s.unit;
          old.nodes.forEach(function (n) { was[n.key] = n.q; });
          s.nodes.forEach(function (n) { var q = was[n.key] || (n.hub || n.of || n).up && was[(n.hub || n.of || n).up.key]; n.from = q ? [q[0] * k, q[1] * k, q[2]] : n.to; n.q = n.from.slice(); n.grow = !was[n.key]; });
          s.age = 0;
        }
        if (!old && (c.fresh || first && entry < 1)) {
          var mid = s.nodes[0].to;
          s.nodes.forEach(function (n) { n.from = mid; n.q = mid.slice(); n.grow = n.kind !== 2; });
          s.age = c.fresh ? -.3 : -.12 * Math.min(6, cards.indexOf(c)); c.fresh = false;
        }
        c.scene = s; unload(c);
      }
      if (!c.lines) {
        trace(c.scene);
        c.lines = batch(quads.line, c.scene.lines, [3, 3, 3, 3]);
        c.pages = batch(quads.page, c.scene.sorted, [4, 3, 1]);
        c.labels = texture(labels(c.scene.names));
      }
      if (!c.title) { var t = title(c.p.name); c.title = texture(t); c.name = t.width / 128; }
    }
    function theme() {
      /* follows the resolved text colour, so an app that forces a colour scheme is respected too */
      dark = isDark(root); var t = THEMES[dark ? 'dark' : 'light'], k = dark ? 'dark' : 'light';
      colors = {}; Object.keys(t).forEach(function (k) { colors[k] = rgb(t[k]); });
      if (!atlas[k]) {
        atlas[k] = texture(document.createElement('canvas'));
        logos(dark, function (c) { if (dead || gl.isContextLost()) return; gl.deleteTexture(atlas[k]); atlas[k] = texture(c); if (!raf) run(); });
      }
    }
    function measure() {
      var top = pane.scrollTop, more = long > H + 1 ? 420 : 0;
      tall = Math.min(long, H + more * 2); from = Math.round(Math.max(0, Math.min(long - tall, top - more)));
      var r = ratio = Math.min(window.devicePixelRatio || 1, cap, Math.sqrt(14e6 / Math.max(1, W * tall)), 8192 / Math.max(1, tall, W));
      var w = Math.max(1, Math.round(W * r)), h = Math.max(1, Math.round(tall * r));
      if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
      canvas.style.top = from + 'px'; canvas.style.height = tall + 'px';
            hall = h;
      dirty = false;
    }
    /* where a rectangle of the page falls on the canvas, in its pixels from the bottom left */
    function boxed(x, y, w, h) { var r = ratio, t = Math.round((y - from) * r), d = Math.round(h * r); return [Math.round(x * r), hall - t - d, Math.round(w * r), d]; }
    /* the greeting as a stencil: the contour lines show through the letters */
    function greeting() {
      var w = col.clientWidth, h = hello.offsetHeight, key = [w, h, ratio].join();
      if (letters && letters.key === key) return letters;
      var c = document.createElement('canvas'), g = c.getContext('2d'), size = parseFloat(getComputedStyle(hello).fontSize), type = function (s) { return '600 ' + s + 'px -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif'; };
      c.width = Math.round(w * ratio); c.height = Math.round(h * ratio); g.scale(ratio, ratio); g.font = type(size);
      var text = hello.textContent, wide = g.measureText(text).width;
      /* a long name gets smaller letters; small sizes are cut wider, so measure again */
      for (var i = 0; i < 3 && wide > w - 8; i++) { size *= (w - 10) / wide; g.font = type(size); wide = g.measureText(text).width; }
      g.textAlign = 'center'; g.textBaseline = 'middle'; g.fillText(text, w / 2, h / 2);
      if (letters) gl.deleteTexture(letters.t);
      return letters = { key: key, t: texture(c), wide: wide };
    }
    /* one landscape of contour lines runs under the whole page: hardly there behind it, in colour inside the greeting
       and along the search field while it is in use. mode 0, 1, 2 */
    function land(mode, x, y, w, h, extra) {
      var u = prog.land.u, b = boxed(x, y, w, h);
      gl.viewport(b[0], b[1], b[2], b[3]); gl.scissor(b[0], b[1], b[2], b[3]);
      gl.uniform1i(u.uMode, mode); gl.uniform4f(u.uBox, b[0], b[1], b[2], b[3]); gl.uniform4fv(u.uMore, extra);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    }
    function page(top) {
      var u = prog.land.u, y0 = Math.max(top, from), g = greeting();
      gl.useProgram(prog.land.p); gl.bindVertexArray(air); gl.enable(gl.BLEND);
      gl.uniform2f(u.uOrigin, W / 2 * ratio, hall + from * ratio); gl.uniform1f(u.uPx, ratio); gl.uniform1f(u.uT, clock); gl.uniform1f(u.uDark, dark ? 1 : 0);
      gl.uniform3fv(u['uC[0]'], FILMS[0].map(rgb).flat()); gl.uniform3fv(u.uInk, colors.ink); gl.uniform3f(u.uPtr, ptr[0] - W / 2, ptr[1], ptr[2]);
      gl.uniform1i(u.uText, 0); gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, g.t);
      var hy = col.offsetTop + hello.offsetTop, fy = col.offsetTop + field.offsetTop, fx = col.offsetLeft + field.offsetLeft, fw = field.offsetWidth, fh = field.offsetHeight;
      land(0, 0, y0, W, H, [col.clientWidth / 2, hy, col.offsetTop + grid.offsetTop - 24, 0]);
      if (hy + hello.offsetHeight > top) land(1, col.offsetLeft, hy, col.clientWidth, hello.offsetHeight, [entry, g.wide, 0, 0]);
      if (lit > .004 && fy + fh + 40 > top) land(2, fx - 44, fy - 44, fw + 88, fh + 88, [fw / 2, fh / 2, lit, 12]);
    }
    function draw() {
      if (dirty) measure();
      gl.scissor(0, 0, canvas.width, canvas.height); gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT);
      var top = pane.scrollTop; page(top);
      cards.forEach(function (c, i) {
        if (c.li.hidden || c.at[1] + c.dy > top + H + 60 || c.at[1] + c.at[3] + c.dy < top - 60) return;
        prepare(c);
        /* one pixel in: the border belongs to the card */
        var b = boxed(c.at[0] + c.dx + 1, c.at[1] + c.dy + 1, c.at[2] - 2, c.at[3] - 2), asp = b[2] / b[3], s = c.scene, hold = s.h / s.unit / 2;
        /* the camera sways instead of circling, so the graph always reads as a map */
        var yaw = Math.sin(clock * .13 + i * 1.7) * .1 + c.yaw, pit = Math.sin(clock * .09 + i) * .03 + c.pitch;
        var fit = Math.max(hold / .2877, s.w / s.unit / 2 / (.2877 * asp)), dist = fit * (1 - c.near * .045);
        var eye = [Math.sin(yaw) * Math.cos(pit) * dist, Math.sin(pit) * dist, Math.cos(yaw) * Math.cos(pit) * dist];
        var cam = look(eye, [0, 0, 0], .56, asp), m = cam.m, src = new Float32Array(s.marks.length * 4);
        /* the light keeps one scale on every tile: its waves are measured in pixels, not in tiles */
        var unit = Math.max(270, Math.min(470, c.at[3])) * ratio, ux = b[2] / unit, uy = b[3] / unit;
        s.marks.forEach(function (k, j) {
          var q = k.of.q, w = m[3] * q[0] + m[7] * q[1] + m[11] * q[2] + m[15];
          src.set([(m[0] * q[0] + m[4] * q[1] + m[8] * q[2] + m[12]) / w * ux, (m[1] * q[0] + m[5] * q[1] + m[9] * q[2] + m[13]) / w * uy, k.phase, k.power], j * 4);
        });
        gl.viewport(b[0], b[1], b[2], b[3]); gl.scissor(b[0], b[1], b[2], b[3]);
        gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, atlas[dark ? 'dark' : 'light']);
        gl.useProgram(prog.air.p); gl.bindVertexArray(air);
        light(gl, prog.air, { box: b, px: ratio, unit: unit, time: clock, dark: dark, base: colors.bg, round: 11 * ratio, kind: c.kind, sources: src, pointer: [c.mx * ux, c.my * uy, c.near], lean: [yaw, -pit], foot: c.foot * ratio / b[3] });
        /* far pages first, so every edge can blend; the names over them all */
        s.nodes.map(function (p) { return [p.kind > 2 ? -1 : m[3] * p.q[0] + m[7] * p.q[1] + m[11] * p.q[2] + 99, p]; }).sort(function (a, b) { return b[0] - a[0]; }).forEach(function (e, j) {
          var p = e[1]; s.sorted.set([p.q[0], p.q[1], p.q[2], p.s * (p.grow ? Math.max(.001, p.k || 0) : 1), p.bad ? 1 : 0, p.turn, p.kind, p.cell], j * 8);
        });
        gl.bindBuffer(gl.ARRAY_BUFFER, c.pages.b); gl.bufferSubData(gl.ARRAY_BUFFER, 0, s.sorted);
        [['line', 'lines'], ['page', 'pages']].forEach(function (pass) {
          var P = prog[pass[0]], u = P.u, g = c[pass[1]];
          if (!g.n) return;
          gl.useProgram(P.p); gl.uniform1f(u.uT, clock); gl.uniformMatrix4fv(u.uM, false, m); gl.uniform3fv(u.uEye, eye); gl.uniform2f(u.uFog, dist, dist + 4);
          if (u.uStem) { gl.uniform3fv(u.uStem, colors.stem); gl.uniform3fv(u.uLink, colors.link); gl.uniform2f(u.uRes, b[2], b[3]); gl.uniform1f(u.uPx, ratio); }
          else {
            ['Bg', 'Page', 'Ink', 'Err', 'Edge', 'Folder', 'Root'].forEach(function (n) { gl.uniform3fv(u['u' + n], colors[n.toLowerCase()]); });
            gl.uniform3fv(u.uR, cam.x); gl.uniform3fv(u.uU, cam.y); gl.uniform1f(u.uName, c.name); gl.uniform1f(u.uNames, Math.max(1, s.names.length));
            gl.uniform1i(u.uLogo, 0); gl.uniform1i(u.uTitle, 1); gl.uniform1i(u.uLabel, 2);
            gl.activeTexture(gl.TEXTURE1); gl.bindTexture(gl.TEXTURE_2D, c.title); gl.activeTexture(gl.TEXTURE2); gl.bindTexture(gl.TEXTURE_2D, c.labels); gl.activeTexture(gl.TEXTURE0);
          }
          gl.bindVertexArray(g.vao); gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, g.v, g.n);
        });
      });
    }
    function step(dt) {
      busy = entry < 1; entry = Math.min(1, entry + dt / .85);
      ptr[2] += (want - ptr[2]) * Math.min(1, dt * 6);
      var on = document.activeElement === input ? 1 : 0; lit += (on - lit) * Math.min(1, dt * 11); if (Math.abs(on - lit) > .01) busy = true;
      cards.forEach(function (c) {
        [['yaw', 'vy', 'ty'], ['pitch', 'vp', 'tp'], ['near', 'vn', 'tn']].forEach(function (s) {
          c[s[1]] += ((c[s[2]] - c[s[0]]) * 22 - c[s[1]] * 8.2) * dt; c[s[0]] += c[s[1]] * dt;
          if (Math.abs(c[s[1]]) > .004) busy = true;
        });
        if (c.dx || c.dy) {
          var d = Math.exp(-dt * 13); c.dx *= d; c.dy *= d; busy = true;
          if (Math.abs(c.dx) + Math.abs(c.dy) < .3) c.dx = c.dy = 0;
          shift(c);
        }
        var s = c.scene;
        if (!s || s.age === undefined) return;
        s.age += dt / .45; busy = true;
        var k = Math.max(0, Math.min(1, s.age)), e = 1 - Math.pow(1 - k, 3);
        s.nodes.forEach(function (n) { for (var i = 0; i < 3; i++) n.q[i] = n.from[i] + (n.to[i] - n.from[i]) * e; n.k = e; });
        if (k === 1) { delete s.age; s.nodes.forEach(function (n) { n.grow = false; }); }
        if (c.lines) { trace(s); gl.bindBuffer(gl.ARRAY_BUFFER, c.lines.b); gl.bufferSubData(gl.ARRAY_BUFFER, 0, s.lines); }
      });
    }
    function frame(now) {
      raf = requestAnimationFrame(frame);
      if (now - last < (busy ? 14 : 31)) return; /* the slow drift needs no more than 30 pictures a second */
      var dt = Math.min((now - last) / 1000, .04); last = now;
      clock += dt; step(dt); draw();
    }
    function run() {
      cancelAnimationFrame(raf); raf = 0;
      if (dead || !shown || gl.isContextLost()) return;
      if (window.MemorieRest.still) return;
      if (calm.matches) { lit = document.activeElement === input ? 1 : 0; return void draw(); }
      last = performance.now(); raf = requestAnimationFrame(frame);
    }
    /* nothing stops half way when the window goes to rest */
    function finish() {
      entry = 1; busy = false; lit = document.activeElement === input ? 1 : 0;
      cards.forEach(function (c) {
        var s = c.scene; c.dx = c.dy = 0; shift(c);
        if (s && s.age !== undefined) { s.nodes.forEach(function (n) { n.q = n.to; n.grow = false; }); delete s.age; unload(c); }
      });
      now();
    }
    /* sizes and scrolling are drawn in the same frame, so the pictures never trail behind their tiles */
    function now() { if (!dead && shown && !document.hidden && !gl.isContextLost()) draw(); }

    cards.forEach(function (c) {
      on(c.a, 'pointermove', function (e) {
        var b = c.a.getBoundingClientRect();
        c.ty = ((e.clientX - b.left) / b.width - .5) * -.3; c.tp = ((e.clientY - b.top) / b.height - .5) * .14; c.tn = 1; busy = true;
        c.mx = (e.clientX - b.left) / b.width * 2 - 1; c.my = 1 - (e.clientY - b.top) / b.height * 2;
      });
      on(c.a, 'pointerleave', function () { c.ty = c.tp = 0; c.tn = c.a.matches(':focus-visible') ? 1 : 0; });
      on(c.a, 'focus', function () { if (c.a.matches(':focus-visible')) c.tn = 1; });
      on(c.a, 'blur', function () { c.tn = 0; });
    });
    on(pane, 'scroll', function () { var t = pane.scrollTop; if (t < from && from > 0 || t + H > from + tall) dirty = true; now(); }, { passive: true });
    on(canvas, 'webglcontextlost', function (e) { e.preventDefault(); cancelAnimationFrame(raf); raf = 0; root.classList.add('flat'); });
    on(canvas, 'webglcontextrestored', function () { root.classList.remove('flat'); atlas = {}; prog = null; build(); theme(); now(); run(); });
    on(document, 'memorierest', function () { if (window.MemorieRest.still && !document.hidden) finish(); run(); }); on(calm, 'change', function () { finish(); run(); });
    on(input, 'focus', function () { if (calm.matches) run(); }); on(input, 'blur', function () { if (calm.matches) run(); });
    on(root, 'pointermove', function (e) { var b = root.getBoundingClientRect(); ptr[0] = e.clientX - b.left; ptr[1] = e.clientY - b.top; want = 1; });
    on(root, 'pointerleave', function () { want = 0; });
    on(scheme, 'change', function () { theme(); run(); });
    var ro = new ResizeObserver(function () {
      if (!arrange()) return;
      /* while the window is being dragged the picture only scales; it is laid out again once the size settles */
      dirty = true; clearTimeout(late); late = setTimeout(function () { late = 0; busy = true; now(); if (window.MemorieRest.still) finish(); }, 140); now();
    }); ro.observe(pane); if (host !== pane) ro.observe(host);
    var io = new IntersectionObserver(function (e) { shown = e[e.length - 1].isIntersecting; run(); }); io.observe(root);
    var mo = new MutationObserver(function () { theme(); if (!raf) now(); });
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ['class', 'style', 'data-theme'] });

    function stop() { dead = true; stat.stop(); cancelAnimationFrame(raf); clearTimeout(late); off.forEach(function (f) { f(); }); ro.disconnect(); io.disconnect(); mo.disconnect(); }
    try { build(); theme(); draw(); } catch (e) { stop(); release(gl); throw e; }
    run(); if (!raf) finish(); stat.go();

    return function () {
      if (dead) return;
      keep(); resting = clock; stop();
      root.remove(); if (gl.isContextLost()) return;
      cards.forEach(function (c) { unload(c); if (c.title) gl.deleteTexture(c.title); c.title = null; }); if (letters) gl.deleteTexture(letters.t);
      /* logos still on their way are asked for again by the next one */
      Object.keys(atlas).forEach(function (k) { if (!drawn[k === 'dark']) { gl.deleteTexture(atlas[k]); delete atlas[k]; } });
      park('home', { canvas: canvas, gl: gl, prog: prog, quads: quads, air: air, atlas: atlas });
    };
  }

  /* the light alone, behind any view. Node positions and radii are in CSS pixels from the top left */
  function airMount(host, id) {
    var had = take('air'), canvas = had ? had.canvas : el('canvas'), gl = had ? had.gl : canvas.getContext('webgl2', { antialias: false, depth: false, alpha: false, powerPreference: 'low-power' });
    var kind = family(id), r = rng(String(id)), nodes = [], raf = 0, last = 0, clock = 40, dead = false, shown = true, P = had && had.P, dark, w = 1, h = 1, px = 1, ptr = [0, 0, 0], want = 0;
    var calm = matchMedia('(prefers-reduced-motion: reduce)'), scheme = matchMedia('(prefers-color-scheme: dark)'), off = [];
    canvas.setAttribute('aria-hidden', 'true'); canvas.style.cssText = 'position:absolute;inset:0;width:100%;height:100%;pointer-events:none'; host.prepend(canvas);
    if (!gl) { canvas.remove(); return { setNodes: function () {}, destroy: function () {} }; }
    var rest = [0, 1, 2, 3].map(function () { return [r() * 2.4 - 1.2, r() * 1.6 - .8, r() * 6.28, .6]; });
    function build() {
      if (P) return; P = compile(gl, AIR_V, AIR_F); gl.useProgram(P.p); gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
      gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW); gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    }
    function size() { px = Math.min(devicePixelRatio || 1, 2); w = host.clientWidth || 1; h = host.clientHeight || 1; canvas.width = Math.round(w * px); canvas.height = Math.round(h * px); if (!gl.isContextLost()) draw(); if (!raf) run(); }
    function draw() {
      var src = nodes.length ? nodes.map(function (n, i) { return [(n.x / w * 2 - 1) * w / h, 1 - n.y / h * 2, i * 2.4, Math.min(.8, .3 + (n.r || 0) / 120)]; }) : rest;
      gl.viewport(0, 0, canvas.width, canvas.height);
      light(gl, P, { box: [0, 0, canvas.width, canvas.height], px: px, time: clock, dark: dark, base: rgb(THEMES[dark ? 'dark' : 'light'].bg), kind: kind, sources: new Float32Array(src.flat()), pointer: ptr, lean: [0, 0], foot: 0 });
    }
    function frame(now) { raf = requestAnimationFrame(frame); if (now - last < 14) return; var dt = Math.min((now - last) / 1000, .04); last = now; clock += dt; ptr[2] += (want - ptr[2]) * Math.min(1, dt * 5); draw(); }
    function run() { cancelAnimationFrame(raf); raf = 0; if (dead || !shown || window.MemorieRest.still || gl.isContextLost()) return; if (calm.matches) return draw(); last = performance.now(); raf = requestAnimationFrame(frame); }
    function on(t, n, f) { t.addEventListener(n, f); off.push(function () { t.removeEventListener(n, f); }); }
    function theme() { dark = isDark(host); if (!raf) run(); }
    on(host, 'pointermove', function (e) { var b = host.getBoundingClientRect(); ptr[0] = ((e.clientX - b.left) / w * 2 - 1) * w / h; ptr[1] = 1 - (e.clientY - b.top) / h * 2; want = 1; });
    on(host, 'pointerleave', function () { want = 0; }); on(document, 'memorierest', run); on(calm, 'change', run); on(scheme, 'change', theme);
    on(canvas, 'webglcontextlost', function (e) { e.preventDefault(); }); on(canvas, 'webglcontextrestored', function () { P = null; build(); run(); });
    var mo = new MutationObserver(theme), ro = new ResizeObserver(size), io = new IntersectionObserver(function (e) { shown = e[e.length - 1].isIntersecting; run(); });
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ['class', 'style', 'data-theme'] });
    try { build(); } catch (e) { console.warn('The light is not shown:', e); off.forEach(function (f) { f(); }); canvas.remove(); release(gl); return { setNodes: function () {}, destroy: function () {} }; }
    dark = isDark(host); ro.observe(host); io.observe(canvas);
    return {
      setNodes: function (list) { nodes = list.slice().sort(function (a, b) { return (b.r || 0) - (a.r || 0); }).slice(0, 12); if (!raf) run(); },
      destroy: function () { if (dead) return; dead = true; cancelAnimationFrame(raf); off.forEach(function (f) { f(); }); ro.disconnect(); io.disconnect(); mo.disconnect(); canvas.remove(); park('air', { canvas: canvas, gl: gl, P: P }); }
    };
  }

  window.MemorieHome = { sources: sources, mount: mount, ago: ago, tokens: tokens, percent: percent };
  window.MemorieAir = { mount: airMount };
})();
