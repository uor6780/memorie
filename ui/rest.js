/* Lets the drawings rest. The slow drift only runs while someone is using the window; it stops a few seconds
   after the last sign of it, so an open window left alone costs nothing. */
(() => {
'use strict';
const USED = 12000, NEWS = 2500; let until = performance.now()+USED, timer = 0, was = false;
const still = () => document.hidden || performance.now() >= until;
function settle() { clearTimeout(timer); const now = still(); if (!now) timer = setTimeout(settle, until-performance.now()+20); if (now !== was) { was = now; document.dispatchEvent(new Event('memorierest')); } }
function stir(ms) { until = Math.max(until, performance.now()+(ms || USED)); if (was || !timer) settle(); }
for (const t of ['pointermove','pointerdown','keydown','wheel','focus','hashchange','resize']) addEventListener(t, () => stir(), {capture:true, passive:true});
addEventListener('blur', e => { if (e.target === window) { until = Math.min(until, performance.now()+NEWS); settle(); } });
document.addEventListener('visibilitychange', () => { if (!document.hidden) until = Math.max(until, performance.now()+USED); settle(); });
for (const q of ['(prefers-color-scheme: dark)','(prefers-reduced-motion: reduce)']) matchMedia(q).addEventListener('change', () => stir(NEWS));
settle();
window.MemorieRest = {get still() { return still(); }, news:() => stir(NEWS)};
})();
