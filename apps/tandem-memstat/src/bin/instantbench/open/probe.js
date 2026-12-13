// The open benchmark's probe. Runs in every document before its scripts, in
// tandem and Chrome alike, over DevTools. Keeps the largest contentful paint,
// the first contentful paint, the long tasks, and the first frame after a
// restore from the back/forward cache, all on the page's clock as ms since the
// epoch. See open/visit.rs.
(() => {
  if (globalThis.__open) return;
  const o = (globalThis.__open = { lcp: null, fcp: null, long: [], shows: [] });
  const origin = performance.timeOrigin;
  try {
    new PerformanceObserver((list) => {
      for (const e of list.getEntries()) o.lcp = origin + e.startTime;
    }).observe({ type: 'largest-contentful-paint', buffered: true });
  } catch (_) {}
  try {
    new PerformanceObserver((list) => {
      for (const e of list.getEntries()) {
        if (e.name === 'first-contentful-paint') o.fcp = origin + e.startTime;
      }
    }).observe({ type: 'paint', buffered: true });
  } catch (_) {}
  try {
    new PerformanceObserver((list) => {
      for (const e of list.getEntries()) {
        o.long.push([origin + e.startTime, origin + e.startTime + e.duration]);
        if (o.long.length > 400) o.long.shift();
      }
    }).observe({ type: 'longtask', buffered: true });
  } catch (_) {}
  // The frame's own timestamp is when it began, which can be before the
  // restore, so the time the callback runs counts, as the frame is drawn.
  addEventListener('pageshow', (e) => {
    if (e.persisted) requestAnimationFrame(() => o.shows.push(origin + performance.now()));
  }, true);
})();
