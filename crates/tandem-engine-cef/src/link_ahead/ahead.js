// Links loaded ahead in the human's tabs. Runs in each main frame before the
// page's scripts. When the pointer rests on a link, or the button goes down on
// it, and the link is safe to load ahead, Chromium is asked to prefetch it with
// one speculation rule. Only one page at a time: a newer link replaces the
// rule, which cancels the older fetch, and a hidden page drops it. A page whose
// Content-Security-Policy refuses the inline rule gets a `<link rel=prefetch>`
// instead, which its policy allows for its own pages: the document goes into
// the HTTP cache, where the click finds it. Nothing else of the page is
// touched.
// The Rust side fills in the lists and the hover delay. See
// crates/tandem-engine-cef/src/link_ahead/mod.rs.
(() => {
  const WORDS = new Set(__WORDS__);
  const PAIRS = __PAIRS__;
  const KEYS = new Set(__KEYS__);
  const HOVER_MS = __HOVER_MS__;
  let rule = null;
  let current = '';
  let timer = 0;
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
    addEventListener('pointerover', (e) => {
      clearTimeout(timer);
      const href = safe(e.target);
      if (href) timer = setTimeout(() => ahead(href), HOVER_MS);
    }, opts);
    addEventListener('pointerout', () => clearTimeout(timer), opts);
  }
  addEventListener('pointerdown', (e) => {
    if (e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
    clearTimeout(timer);
    ahead(safe(e.target));
  }, opts);
})();
