// Page responsiveness for tandem: Event Timing and long animation frames.
// Runs before the page's scripts. Reads one native function and deletes it, so the
// page never sees it. Reports what it saw each time the page hides or goes away,
// then starts over, so each visible stretch of a page is one view. Also notes
// the first paint once.
// The same file runs in other browsers for the benchmark, over DevTools.
(() => {
  const send = globalThis.__tandemPageTiming;
  try { delete globalThis.__tandemPageTiming; } catch (_) {}
  if (typeof send !== 'function' || typeof PerformanceObserver !== 'function') return;
  const KEEP = 500;
  const counted = () => (typeof performance.interactionCount === 'number' ? performance.interactionCount : 0);
  let base = counted();
  let byId = new Map();
  let longFrames = 0, longMax = 0, blocking = 0;
  const observers = [];
  const observe = (type, options, each) => {
    try {
      const o = new PerformanceObserver((list) => list.getEntries().forEach(each));
      o.observe(Object.assign({ type, buffered: true }, options));
      observers.push([o, each]);
    } catch (_) {}
  };
  observe('event', { durationThreshold: 16 }, (e) => {
    if (!e.interactionId) return;
    const had = byId.get(e.interactionId);
    if (had === undefined && byId.size >= KEEP) return;
    byId.set(e.interactionId, Math.max(had || 0, Math.round(e.duration)));
  });
  observe('long-animation-frame', {}, (e) => {
    longFrames += 1;
    longMax = Math.max(longMax, Math.round(e.duration));
    blocking += Math.round(e.blockingDuration || 0);
  });
  const flush = () => {
    // Entries still queued for the observers count toward this view.
    observers.forEach(([o, each]) => o.takeRecords().forEach(each));
    const now = counted();
    const view = {
      count: Math.max(now - base, byId.size),
      interactions: Array.from(byId.values()),
      long_frames: longFrames,
      long_frame_max_ms: longMax,
      blocking_ms: blocking,
    };
    base = now;
    byId = new Map();
    longFrames = 0; longMax = 0; blocking = 0;
    if (view.count === 0 && view.long_frames === 0) return;
    try { send(JSON.stringify(view)); } catch (_) {}
  };
  // Tells the browser when the page first painted, so a cover over a page
  // loading again can lift. Sent once, before any view.
  try {
    const paint = new PerformanceObserver((list) => {
      if (!list.getEntriesByName('first-contentful-paint').length) return;
      paint.disconnect();
      try { send('"painted"'); } catch (_) {}
    });
    paint.observe({ type: 'paint', buffered: true });
  } catch (_) {}
  addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'hidden') flush();
  }, true);
  addEventListener('pagehide', flush, true);
  addEventListener('tandem-timing-flush', flush, true);
})();
