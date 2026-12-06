// Links loaded ahead in the human's tabs. Runs in each main frame before the
// page's scripts. When the pointer rests on a link, or the button goes down on
// it, and the link is safe to load ahead, Chromium is asked to prefetch it with
// one speculation rule. Only one page at a time: a newer link replaces the
// rule, which cancels the older fetch, and a hidden page drops it. A page whose
// Content-Security-Policy refuses the inline rule gets a `<link rel=prefetch>`
// instead, which its policy allows for its own pages: the document goes into
// the HTTP cache, where the click finds it. Nothing else of the page is
// touched.
// With INTENT, only rest counts: each fast move on the link starts the hover
// wait again, so a pointer sweeping past on its way elsewhere loads nothing.
// With SLOW_ONLY, the hover counts only where a press would not leave time:
// when this page's own document took longer to its first byte than a person
// holds the button.
// The Rust side fills in the lists, the hover delay, INTENT and SLOW_ONLY. See
// crates/tandem-engine-cef/src/link_ahead/mod.rs.
(() => {
  const WORDS = new Set(__WORDS__);
  const PAIRS = __PAIRS__;
  const KEYS = new Set(__KEYS__);
  const HOVER_MS = __HOVER_MS__;
  const INTENT = __INTENT__;
  const SLOW_ONLY = __SLOW_ONLY__;
  // Faster than this, in CSS px per ms, the pointer is passing, not resting.
  const FAST = 0.3;
  // A round trip at least this long, in ms, outlasts a press: a person holds
  // the button about 100 ms.
  const SLOW_RTT = 100;

  // Whether a fetch takes longer than a press leaves: this page's document
  // took that long to its first byte. A document from the cache or loaded
  // ahead says nothing of the network, so Chromium's estimate stands in. It
  // starts at 100 ms before it has seen enough, so only above that counts.
  const slow = () => {
    const n = performance.getEntriesByType('navigation')[0];
    if (n && n.transferSize > 0 && !n.deliveryType) {
      return n.responseStart - n.requestStart >= SLOW_RTT;
    }
    const c = navigator.connection;
    return !!c && c.rtt > SLOW_RTT;
  };

  let rule = null;
  let current = '';
  let timer = 0;
  // The safe link under the pointer, while a hover may load it.
  let hovered = '';
  let last = null;
  // Set once the page's policy refused a rule: links go through the cache.
  let cached = false;

  const split = (s) => s.toLowerCase().split(/[^a-z0-9]+/).filter(Boolean);
  // Mirrors tandem_core::acting::acts.
  const acts = (url) => {
    const words = split(url.pathname).concat(split(url.search.slice(1)));
    if (words.some((w) => WORDS.has(w))) return true;
    for (let i = 1; i < words.length; i++) {
      if (PAIRS.some(([a, b]) => words[i - 1] === a && words[i] === b)) return true;
    }
    for (const k of url.searchParams.keys()) if (KEYS.has(k.toLowerCase())) return true;
    return false;
  };

  // The address to load ahead for the link under `target`, or ''.
  const safe = (target) => {
    const a = target && target.closest ? target.closest('a[href]') : null;
    if (!a || a.hasAttribute('download')) return '';
    const t = a.getAttribute('target');
    if (t && t !== '_self') return '';
    let url;
    try { url = new URL(a.href, location.href); } catch (_) { return ''; }
    if (url.protocol !== 'https:' && url.protocol !== 'http:') return '';
    if (url.origin !== location.origin) return '';
    url.hash = '';
    const here = new URL(location.href);
    here.hash = '';
    if (url.href === here.href || acts(url)) return '';
    return url.href;
  };

  const element = (href) => {
    if (cached) {
      const link = document.createElement('link');
      link.rel = 'prefetch';
      link.href = href;
      return link;
    }
    const script = document.createElement('script');
    script.type = 'speculationrules';
    script.textContent = JSON.stringify({ prefetch: [{ source: 'list', urls: [href] }] });
    return script;
  };

  const place = (href) => {
    const next = element(href);
    (document.head || document.documentElement).append(next);
    if (rule) rule.remove();
    rule = next;
  };

  const ahead = (href) => {
    if (!href || href === current) return;
    current = href;
    place(href);
  };

  // The policy refused the rule: load the current link through the cache, and
  // every later one.
  document.addEventListener('securitypolicyviolation', (e) => {
    const t = e.target;
    if (cached || !t || t.type !== 'speculationrules' || t !== rule) return;
    cached = true;
    if (current) place(current);
  }, { capture: true, passive: true });

  // A tab in the background holds nothing ahead.
  const drop = () => {
    clearTimeout(timer);
    hovered = '';
    if (rule) rule.remove();
    rule = null;
    current = '';
  };

  const opts = { capture: true, passive: true };
  addEventListener('pagehide', drop, opts);
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'hidden') drop();
  }, opts);
  if (HOVER_MS >= 0) {
    const wait = () => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        if (!SLOW_ONLY || slow()) ahead(hovered);
      }, HOVER_MS);
    };
    // Moving between parts of one link keeps its wait going.
    addEventListener('pointerover', (e) => {
      const href = safe(e.target);
      if (href === hovered) return;
      clearTimeout(timer);
      hovered = href;
      if (href) wait();
    }, opts);
    addEventListener('pointerout', (e) => {
      if (e.relatedTarget && safe(e.relatedTarget) === hovered) return;
      clearTimeout(timer);
      hovered = '';
    }, opts);
    if (INTENT) {
      addEventListener('pointermove', (e) => {
        const prev = last;
        last = { x: e.clientX, y: e.clientY, t: e.timeStamp };
        if (!hovered || !prev || e.timeStamp <= prev.t) return;
        const speed = Math.hypot(e.clientX - prev.x, e.clientY - prev.y) / (e.timeStamp - prev.t);
        if (speed > FAST) wait();
      }, opts);
    }
  }
  addEventListener('pointerdown', (e) => {
    if (e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
    clearTimeout(timer);
    hovered = '';
    ahead(safe(e.target));
  }, opts);
})();
