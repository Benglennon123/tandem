// Links loaded ahead in the human's tabs. See ADR 0062. Runs in each main frame
// before the page's scripts, only on pages that allow it. When the button goes
// down on a link, or the pointer rests on it where the network is slow, and the
// link is safe to load ahead, Chromium is asked to prefetch it with one
// speculation rule. Only one page at a time: a newer link replaces the rule,
// which cancels the older fetch, and a hidden page drops it. A page whose
// Content-Security-Policy refuses the inline rule gets a `<link rel=prefetch>`
// instead, which its policy allows for its own pages: the document goes into
// the HTTP cache, where the click finds it. Nothing else of the page is
// touched.
// The script evaluates to a function that turns it on or off, which the
// renderer calls while an agent holds the tab. The page never sees it.
// `safe` mirrors tandem_engine_cef::link_ahead::rules::address, and `acts` and
// `secret` mirror tandem_core::acting. The Rust side fills in the lists. See
// crates/tandem-engine-cef/src/link_ahead/mod.rs.
(() => {
  const WORDS = new Set(__WORDS__);
  const PAIRS = __PAIRS__;
  const KEYS = new Set(__KEYS__);
  const SECRET_RUN = __SECRET_RUN__;
  const FILES = new Set(__FILES__);
  const OPT_OUT = __OPT_OUT__;
  // How long the pointer rests on a link before it loads ahead, in ms.
  const HOVER_MS = 80;
  // A round trip at least this long, in ms, outlasts a press: a person holds
  // the button about 100 ms.
  const SLOW_RTT = 100;

  // Whether a fetch takes longer than a press leaves: this page's document
  // took that long to its first byte. A document from the cache or loaded
  // ahead says nothing of the network, so Chromium's estimate stands in. It
  // starts at 100 ms before it has seen enough, so only above that counts.
  // Save-Data asks for fewer requests: then only a press counts.
  const slow = () => {
    const c = navigator.connection;
    if (c && c.saveData) return false;
    const n = performance.getEntriesByType('navigation')[0];
    if (n && n.transferSize > 0 && !n.deliveryType) {
      return n.responseStart - n.requestStart >= SLOW_RTT;
    }
    return !!c && c.rtt > SLOW_RTT;
  };

  let on = true;
  let rule = null;
  let current = '';
  let timer = 0;
  // The safe link under the pointer, while a hover may load it.
  let hovered = '';
  // Set once the page's policy refused a rule: links go through the cache.
  let cached = false;

  const words = (s) => s.toLowerCase().split(/[^a-z0-9]+/).filter(Boolean);
  // Mirrors tandem_core::acting::acts.
  const acts = (url) => {
    const all = words(url.pathname).concat(words(url.search.slice(1)));
    if (all.some((w) => WORDS.has(w))) return true;
    for (let i = 1; i < all.length; i++) {
      if (PAIRS.some(([a, b]) => all[i - 1] === a && all[i] === b)) return true;
    }
    for (const k of url.searchParams.keys()) {
      if (words(k).some((w) => KEYS.has(w))) return true;
    }
    return false;
  };
  // Mirrors tandem_core::acting::carries_secret.
  const UUID = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/i;
  const secret = (url) => [url.pathname, url.search.slice(1)].some((s) =>
    UUID.test(s) || s.split(/[^A-Za-z0-9]+/).some((run) => {
      const digits = run.replace(/[^0-9]/g, '').length;
      return run.length >= SECRET_RUN && digits >= 2 && run.length - digits >= 2;
    }));

  // The address to load ahead for the link under `target`, or ''.
  const safe = (target) => {
    const a = target && target.closest ? target.closest('a[href]') : null;
    if (!a || a.hasAttribute('download')) return '';
    if (a.hasAttribute('data-confirm') || a.hasAttribute('data-turbo-confirm')) return '';
    if (a.hasAttribute('onclick')) return '';
    const base = document.querySelector('base[target]');
    const t = a.getAttribute('target') || (base && base.getAttribute('target'));
    if (t && t !== '_self') return '';
    if ((a.getAttribute('role') || '').toLowerCase() === 'button') return '';
    const m = a.getAttribute('data-method') || a.getAttribute('data-turbo-method');
    if (m && m.toLowerCase() !== 'get') return '';
    if (a.relList.contains('nofollow')) return '';
    if (OPT_OUT.some((c) => a.classList.contains(c))) return '';
    let url;
    try { url = new URL(a.href, location.href); } catch (_) { return ''; }
    if (url.protocol !== 'https:' && url.protocol !== 'http:') return '';
    if (url.origin !== location.origin) return '';
    url.hash = '';
    const here = new URL(location.href);
    here.hash = '';
    if (url.href === here.href) return '';
    const last = url.pathname.split('/').pop();
    const dot = last.lastIndexOf('.');
    if (dot >= 0 && FILES.has(last.slice(dot + 1).toLowerCase())) return '';
    if (acts(url) || secret(url)) return '';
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
    if (!on || !href || href === current) return;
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

  // A tab in the background, or one an agent holds, holds nothing ahead.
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
  // Moving between parts of one link keeps its wait going.
  addEventListener('pointerover', (e) => {
    if (!on) return;
    const href = safe(e.target);
    if (href === hovered) return;
    clearTimeout(timer);
    hovered = href;
    if (href) {
      timer = setTimeout(() => {
        if (slow()) ahead(hovered);
      }, HOVER_MS);
    }
  }, opts);
  addEventListener('pointerout', (e) => {
    if (e.relatedTarget && safe(e.relatedTarget) === hovered) return;
    clearTimeout(timer);
    hovered = '';
  }, opts);
  addEventListener('pointerdown', (e) => {
    if (!on || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
    clearTimeout(timer);
    hovered = '';
    ahead(safe(e.target));
  }, opts);

  return (next) => {
    on = !!next;
    if (!on) drop();
  };
})();
