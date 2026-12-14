// Page responsiveness for tandem: Event Timing and long animation frames.
// Runs before the page's scripts. Reads one native function and deletes it, so the
// page never sees it. Reports what it saw each time the page hides or goes away,
// then starts over, so each visible stretch of a page is one view. Also notes
// the first paint once, and where the document's load time went, once.
// The same file runs in other browsers for the benchmark, over DevTools.
(() => {
  const send = globalThis.__tandemPageTiming;
  try { delete globalThis.__tandemPageTiming; } catch (_) {}
  if (typeof send !== 'function' || typeof PerformanceObserver !== 'function') return;
  const KEEP = 500;
  const later = globalThis.setTimeout.bind(globalThis);
  // A page loading in a background tab is not waited on, so its load is not sent.
  // A prerendered page is hidden until it is shown, and counts from then.
  const startedHidden = document.visibilityState === 'hidden' && !document.prerendering;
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
  let lcp = 0;
  observe('largest-contentful-paint', {}, (e) => { lcp = Math.max(lcp, e.startTime); });
  let loadSent = startedHidden;
  // Where this document's load time went, from Navigation Timing and paint timing.
  // Sent after the load event, or when the page first hides if that comes first.
  const sendLoad = () => {
    if (loadSent) return;
    const nav = performance.getEntriesByType('navigation')[0];
    if (!nav) return;
    loadSent = true;
    const shown = nav.activationStart || 0;
    const span = (a, b) => (a > 0 && b >= a ? Math.round(b - a) : undefined);
    const since = (t) => (t > 0 ? Math.round(Math.max(0, t - shown)) : undefined);
    const fcpEntry = performance.getEntriesByName('first-contentful-paint')[0];
    const fcp = fcpEntry ? fcpEntry.startTime : 0;
    const kinds = ['navigate', 'reload', 'back_forward', 'prerender'];
    const load = {
      kind: shown > 0 ? 'prerender' : (kinds.includes(nav.type) ? nav.type : 'navigate'),
      cached: nav.deliveryType === 'cache' || (nav.transferSize === 0 && nav.decodedBodySize > 0),
      prefetched: nav.deliveryType === 'navigational-prefetch',
      phases: {
        start: nav.fetchStart > 0 ? Math.round(nav.fetchStart - nav.startTime) : undefined,
        dns: span(nav.domainLookupStart, nav.domainLookupEnd),
        connect: span(nav.connectStart, nav.connectEnd),
        server: span(nav.requestStart, nav.responseStart),
        download: span(nav.responseStart, nav.responseEnd),
        render: fcp > 0 ? span(Math.max(nav.responseStart, shown), fcp) : undefined,
        first_paint: since(fcp),
        largest_paint: since(lcp),
        loaded: since(nav.loadEventEnd),
      },
    };
    try { send(JSON.stringify({ load })); } catch (_) {}
  };
  addEventListener('load', () => later(sendLoad, 0), true);
  const flush = () => {
    // Entries still queued for the observers count toward this view.
    observers.forEach(([o, each]) => o.takeRecords().forEach(each));
    sendLoad();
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
  // A page shown again draws a new frame. Tells the browser once that frame
  // ran, so a cover over a tab brought back can lift.
  addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'hidden') { flush(); return; }
    requestAnimationFrame(() => setTimeout(() => {
      try { send('"painted"'); } catch (_) {}
    }, 0));
  }, true);
  addEventListener('pagehide', flush, true);
  addEventListener('tandem-timing-flush', flush, true);
})();
