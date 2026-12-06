// The instant benchmark's probe. Runs in every document before its scripts, in
// tandem and Chrome alike, over DevTools. Notes when the page first painted, and
// when a page restored from the back/forward cache drew its first frame, both on
// the page's clock as milliseconds since the epoch.
(() => {
  if (globalThis.__instant) return;
  const s = (globalThis.__instant = { fcp: null, shows: [], nav: null });
  const origin = performance.timeOrigin;
  const nav = () => {
    const n = performance.getEntriesByType('navigation')[0];
    if (!n) return null;
    return {
      type: n.type,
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
  addEventListener('pageshow', (e) => {
    if (e.persisted) requestAnimationFrame((t) => s.shows.push(origin + t));
  }, true);
})();
