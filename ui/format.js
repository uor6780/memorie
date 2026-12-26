/* Reads the raw project text of data.js. One line per part, fields divided by |:
   files  path|weight|size|times modified|author|minutes ago|latest update|links|errors now and what the first one says
   ideas  !kind|weight|times modified|author|minutes ago|title|latest update|links|note id
   chats  ~|weight|times modified|author|minutes ago|title|latest update|links
   Links are paths or bare file names divided by spaces. Inside a field, % | newline, a space in a link and a
   leading ! or ~ are written as %25 %7C %0A %20 %21 %7E. */
(() => {
'use strict';
const plain = s => (s || '').replace(/%(25|7C|0A|0D|20|21|7E)/gi, (_,h) => String.fromCharCode(parseInt(h,16)));
const num = s => { const v = parseFloat(s); return isFinite(v) ? v : 0; };
const refs = s => (s || '').split(' ').filter(Boolean).map(plain);
function read(raw) {
  const files = [], notes = [], seen = new Set();
  for (const line of String(raw || '').split('\n')) {
    if (!line.trim()) continue;
    const c = line.split('|');
    if (c[0] === '~' || /^!\w*$/.test(c[0]) && c.length > 5) { if (c.length > 5) notes.push({kind:c[0] === '~' ? 'chat' : 'idea', what:c[0].slice(1), w:num(c[1]), times:num(c[2]), who:c[3], when:num(c[4]), name:plain(c[5]).trim() || 'Untitled', text:plain(c[6]), refs:refs(c[7]), note:c[8] || ''}); continue; }
    const path = plain(c[0]).replace(/^\/+|\/+$/g,'').replace(/\/{2,}/g,'/'); if (!path || seen.has(path)) continue; seen.add(path);
    const cut = path.lastIndexOf('/');
    files.push({path, dir:path.slice(0,Math.max(0,cut)), name:path.slice(cut+1), w:num(c[1]), size:plain(c[2]), times:num(c[3]), who:c[4], when:num(c[5]), text:plain(c[6]), refs:refs(c[7]), err:parseInt(c[8]) || 0, why:plain(c[8]).replace(/^\d+ ?/,'')});
  }
  return {files, notes};
}
/* The files that fit in a drawing: those with errors, then the heaviest. The rest wait inside the nearest folder drawn. */
const shared = 'MEMORIE.md'; // What every agent reads first about the project, so it is always drawn.
function pick(files, most, folders) {
  const dirs = new Set(['']), kept = new Set(), up = d => { const o = []; for (; d && !dirs.has(d); d = d.slice(0,Math.max(0,d.lastIndexOf('/')))) o.push(d); return o; };
  for (const f of files.slice().sort((a,b) => (b.path === shared)-(a.path === shared) || (b.err > 0)-(a.err > 0) || b.w-a.w)) { const add = up(f.dir); if (kept.size+dirs.size+add.length+1 > most || dirs.size+add.length > folders) continue; for (const d of add) dirs.add(d); kept.add(f); }
  const hidden = new Map(); for (const f of files) if (!kept.has(f)) { let d = f.dir; while (!dirs.has(d)) d = d.slice(0,Math.max(0,d.lastIndexOf('/'))); hidden.has(d) ? hidden.get(d).push(f.name) : hidden.set(d,[f.name]); }
  return {files:files.filter(f => kept.has(f)), hidden};
}
/* Finds what a link names: the exact path, else the file of that name in the same folder, else the heaviest one. */
function finder(files) {
  const paths = new Map(), names = new Map(); for (const f of files) { paths.set(f.path ?? f.id, f); names.has(f.name) ? names.get(f.name).push(f) : names.set(f.name,[f]); }
  return (ref, dir) => { const at = paths.get(ref); if (at) return at; const L = names.get(ref); return L ? L.find(f => f.dir === dir) || L.reduce((a,b) => b.w > a.w ? b : a) : null; };
}
/* Equal for two versions of a project that differ only in the passing of time. */
const mark = src => { const {files, notes} = read(src.raw); return JSON.stringify([src.name, files, notes, src.purposes || [], src.relations || [], src.flows || [], src.failing || []], (k,v) => k === 'when' ? undefined : v); };
window.MemorieFormat = {read, pick, finder, mark, shared};
})();
