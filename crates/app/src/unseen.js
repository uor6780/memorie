// Injected before the page by every `--check`, whose window is never shown. In a page nobody can see WebKit
// draws no frames, tells observers nothing and lets timers run once a second. Here the app calls `memorieFrame`
// about 60 times a second, and frames, observers and timers follow it. The normal app never has this.
(() => {
'use strict';
const real = Object.getOwnPropertyDescriptor(Document.prototype, 'hidden');
window.memorieUnseen = {get hidden() { return real.get.call(document); }, frames: 0};
Object.defineProperty(document, 'hidden', {configurable: true, get: () => false});
Object.defineProperty(document, 'visibilityState', {configurable: true, get: () => 'visible'});
for (const type of ['visibilitychange', 'blur']) addEventListener(type, e => { if (e.target === document || e.target === window) e.stopImmediatePropagation(); }, true);

let waiting = new Map(), next = 0; const watchers = new Set();
window.requestAnimationFrame = run => { waiting.set(++next, run); return next; };
window.cancelAnimationFrame = id => { waiting.delete(id); };
const fail = error => queueMicrotask(() => { throw error; });
const timers = new Map(), begin = performance.now(); let started = 1e6;
window.setTimeout = (run, delay, ...rest) => { timers.set(++started, {at: performance.now()+(+delay || 0), run, rest}); return started; };
window.clearTimeout = id => { timers.delete(id); };
let last = begin; window.memorieFrame = () => {
  const now = performance.now(); if (now-last < 8) return; last = now; // Calls that waited behind a long task.
  for (const [id, t] of [...timers].sort((a, b) => a[1].at-b[1].at)) if (t.at <= now && timers.delete(id)) try { t.run(...t.rest); } catch (error) { fail(error); }
  const due = waiting; waiting = new Map(); window.memorieUnseen.frames++;
  // A callback may cancel another one of the same frame.
  const cancel = window.cancelAnimationFrame; window.cancelAnimationFrame = id => { due.delete(id); waiting.delete(id); };
  for (const [id, run] of due) if (due.has(id)) try { run(now); } catch (error) { fail(error); }
  window.cancelAnimationFrame = cancel;
  for (const watcher of watchers) try { watcher.look(); } catch (error) { fail(error); }
};
class Watcher {
  constructor(tell) { this.tell = tell; this.seen = new Map(); }
  observe(el) { this.seen.set(el, null); watchers.add(this); }
  unobserve(el) { this.seen.delete(el); }
  disconnect() { this.seen.clear(); watchers.delete(this); }
  takeRecords() { return []; }
  look() {
    const news = [];
    for (const [target, before] of this.seen) { const entry = this.read(target); if (entry.key !== before) { this.seen.set(target, entry.key); news.push(entry); } }
    if (news.length) this.tell(news, this);
  }
}
window.ResizeObserver = class extends Watcher {
  read(target) { const width = target.clientWidth, height = target.clientHeight; return {key: `${width} ${height}`, target, contentRect: new DOMRect(0, 0, width, height)}; }
};
window.IntersectionObserver = class extends Watcher {
  read(target) { const r = target.getBoundingClientRect(), on = target.isConnected && target.checkVisibility() && r.right > 0 && r.bottom > 0 && r.left < innerWidth && r.top < innerHeight; return {key: String(on), target, isIntersecting: on, intersectionRatio: on ? 1 : 0, boundingClientRect: r, time: performance.now()}; }
};
})();
