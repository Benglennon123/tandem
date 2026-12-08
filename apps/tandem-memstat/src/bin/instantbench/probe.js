// The instant benchmark's probe. Runs in every document before its scripts, in
// tandem and Chrome alike, over DevTools. Notes when the page first painted, and
// when a page restored from the back/forward cache made its first frame, both on
// the page's clock as milliseconds since the epoch.
(() => {
  if (globalThis.__instant) return;
  const s = (globalThis.__instant = { fcp: null, shows: [], unhides: [], marks: [], nav: null });
  const origin = performance.timeOrigin;
  const nav = () => {
    const n = performance.getEntriesByType('navigation')[0];
    if (!n) return null;
    return {
      type: n.type,
      delivery: n.deliveryType || '',
      activation: n.activationStart || 0,
      transfer: n.transferSize,
      decoded: n.decodedBodySize,
      dns: n.domainLookupEnd - n.domainLookupStart,
      connect: n.connectEnd - n.connectStart,
    };
  };
  try {
    new PerformanceObserver((list) => {
      for (const e of list.getEntries()) {
        if (e.name !== 'first-contentful-paint' || s.fcp !== null) continue;
        s.nav = nav();
        // A page loaded ahead painted before it was shown. It is on screen
        // from its activation.
        s.fcp = origin + Math.max(e.startTime, s.nav ? s.nav.activation : 0);
      }
    }).observe({ type: 'paint', buffered: true });
  } catch (_) {}
  // A hidden page shown again: a tab returned to, or a page loaded ahead moved
  // into its tab. The first frame after it turns visible counts. A probe added
  // after that still finds the moment it turned visible, buffered.
  try {
    new PerformanceObserver((list) => {
      for (const e of list.getEntries()) {
        if (e.name === 'visible' && e.startTime > 0) s.marks.push(origin + e.startTime);
      }
    }).observe({ type: 'visibility-state', buffered: true });
  } catch (_) {}
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'visible') {
      requestAnimationFrame(() => s.unhides.push(origin + performance.now()));
    }
  }, true);
  // The frame's own timestamp is when it began, which can be before the
  // restore, so the time the callback runs counts, as the frame is drawn.
  addEventListener('pageshow', (e) => {
    if (e.persisted) requestAnimationFrame(() => s.shows.push(origin + performance.now()));
  }, true);
  // For the app phase, where a click stays in its document (see app.rs):
  // when the address changed, each frame that drew new or removed nodes, the
  // click's own event timing, and the main thread's long frames. Kept short.
  const app = (s.app = { pushes: [], frames: [], events: [], loafs: [] });
  const keep = (list, item) => { list.push(item); if (list.length > 600) list.shift(); };
  const now = () => origin + performance.now();
  try {
    const nav = globalThis.navigation;
    if (nav) {
      nav.addEventListener('currententrychange', (e) => {
        if (e.navigationType === 'push' || e.navigationType === 'replace') keep(app.pushes, now());
      });
    }
  } catch (_) {}
  try {
    let queued = false;
    new MutationObserver(() => {
      if (queued) return;
      queued = true;
      requestAnimationFrame(() => { queued = false; keep(app.frames, now()); });
    }).observe(document, { childList: true, subtree: true });
  } catch (_) {}
  try {
    new PerformanceObserver((list) => {
      for (const e of list.getEntries()) {
        if (e.name === 'click' || e.name === 'pointerup' || e.name === 'pointerdown') {
          keep(app.events, { name: e.name, start: origin + e.startTime, dur: e.duration });
        }
      }
    }).observe({ type: 'event', durationThreshold: 16, buffered: true });
  } catch (_) {}
  try {
    new PerformanceObserver((list) => {
      for (const e of list.getEntries()) {
        keep(app.loafs, { start: origin + e.startTime, dur: e.duration, blocking: e.blockingDuration || 0 });
      }
    }).observe({ type: 'long-animation-frame', buffered: true });
  } catch (_) {}
})();
