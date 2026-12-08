// Links loaded ahead in the human's tabs. See ADR 0062 and 0064. Runs in each main frame
// before the page's scripts, only on pages that allow it. When the button goes
// down on a link, or the pointer rests on it where the network is slow, and the
// link is safe to load ahead, Chromium is asked to prefetch it with one
// speculation rule. Only one page at a time: a newer link replaces the rule,
// which cancels the older fetch, and a hidden page drops it. A page whose
// Content-Security-Policy refuses the inline rule gets a `<link rel=prefetch>`
// instead, which its policy allows for its own pages: the document goes into
// the HTTP cache, where the click finds it. Nothing else of the page is
// touched. A link the pointer rests on for 120 ms, or presses, is prerendered
// too, on tandem's patched CEF. A page whose policy refuses the rule hands
// links to the browser process, which adds the rule itself.
// A page that routes its own links, as YouTube and GitHub do, never uses what
// is loaded ahead: its click shows the next page in the same document. Once
// the page pushes a new address into its history, it loads nothing ahead, and
// the browser process remembers the site for the session.
// The script evaluates to a function that turns it on or off, which the
// renderer calls while an agent holds the tab, and which takes the browser
// process's answer to whether a link may be prerendered. The page never sees
// it.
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
  // How long the pointer rests on a link before it prerenders, in ms. A press
  // prerenders too. Tuned on the instant bench, see ADR 0064.
  const PRERENDER_MS = 120;
  // A prerender the pointer left drops back to a prefetch after this long, in
  // ms, unless the pointer comes back, as after an overshoot.
  const LEAVE_MS = 400;
  // A native function that sends a link to the browser process, for a page
  // whose policy refuses the rule, or asks whether a link may be prerendered.
  // Taken out of the page's reach before its scripts run.
  const NATIVE = __NATIVE__;
  const native = typeof globalThis[NATIVE] === 'function' ? globalThis[NATIVE] : null;
  delete globalThis[NATIVE];
  // Taken before the page's scripts can replace it.
  const nav = globalThis.navigation;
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
  // Links asked about and not yet answered.
  const asking = new Set();
  let rule = null;
  let current = '';
  // How far the current link is loaded ahead: 0 not, 1 prefetch, 2 prerender.
  let level = 0;
  let timer = 0;
  // The prerender wait and the wait after the pointer leaves.
  let deep = 0;
  let leave = 0;
  // The safe link under the pointer, while a hover may load it.
  let hovered = '';
  // Set once the page's policy refused a rule: links go through the cache.
  let cached = false;
  // Set instead when the browser process can add the rule.
  let routed = false;
  // Set once the page routes its own links: nothing is loaded ahead.
  let routes = false;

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

  const element = (href, prerender) => {
    if (cached) {
      const link = document.createElement('link');
      link.rel = 'prefetch';
      link.href = href;
      return link;
    }
    const script = document.createElement('script');
    script.type = 'speculationrules';
    const rules = { prefetch: [{ source: 'list', urls: [href] }] };
    if (prerender) rules.prerender = [{ source: 'list', urls: [href] }];
    script.textContent = JSON.stringify(rules);
    return script;
  };

  // Loads `href` ahead to exactly `lvl`, replacing what was there.
  const place = (href, lvl) => {
    current = href;
    level = lvl;
    if (routed) {
      native(href, lvl === 2);
      return;
    }
    const next = element(href, lvl === 2);
    (document.head || document.documentElement).append(next);
    if (rule) rule.remove();
    rule = next;
  };

  // Loads `href` ahead to at least `lvl`.
  const ahead = (href, lvl) => {
    if (cached) lvl = 1;
    if (!on || routes || !href || (href === current && level >= lvl)) return;
    place(href, lvl);
  };

  // The policy refused the rule: send the current link and every later one to
  // the browser process if it can take them, or else through the cache.
  document.addEventListener('securitypolicyviolation', (e) => {
    const t = e.target;
    if (cached || routed || !t || t.type !== 'speculationrules' || t !== rule) return;
    if (native) {
      routed = true;
      rule.remove();
      rule = null;
    } else {
      cached = true;
    }
    if (current) place(current, cached ? 1 : level);
  }, { capture: true, passive: true });

  // Asks the browser process whether `href` may be prerendered: not where the
  // tab would open it in a new tab, as a pinned tab does, since a click on a
  // prerendered link skips that check. Asked each time, since a tab may be
  // pinned at any moment. The answer comes back through the switch.
  const deepen = (href) => {
    if (!on || routes || !href || cached || !native || asking.has(href)) return;
    if (href === current && level === 2) return;
    asking.add(href);
    native(href, false, true);
  };

  const stop = () => {
    clearTimeout(timer);
    clearTimeout(deep);
  };

  // A tab in the background, or one an agent holds, holds nothing ahead.
  const drop = () => {
    stop();
    clearTimeout(leave);
    asking.clear();
    hovered = '';
    if (rule) rule.remove();
    rule = null;
    if (routed && current) native('', false);
    current = '';
    level = 0;
  };

  // The page routes its own links: drop what it holds, at once, so a
  // prerender stops competing with the page the human sees.
  const routing = (tell) => {
    if (routes) return;
    routes = true;
    drop();
    if (tell && native) native(location.href, false, false, true);
  };

  const opts = { capture: true, passive: true };
  // A push to a new address in the same document is a page routing itself.
  // A new fragment is not, nor a replace, which pages use to tidy the address.
  if (nav) {
    nav.addEventListener('currententrychange', (e) => {
      if (routes || e.navigationType !== 'push' || !e.from || !e.from.url) return;
      try {
        const from = new URL(e.from.url);
        const to = new URL(location.href);
        from.hash = '';
        to.hash = '';
        if (from.href !== to.href) routing(true);
      } catch (_) {}
    }, { passive: true });
  }
  addEventListener('pagehide', drop, opts);
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'hidden') drop();
  }, opts);
  // Moving between parts of one link keeps its wait going.
  addEventListener('pointerover', (e) => {
    if (!on) return;
    const href = safe(e.target);
    if (href === hovered) return;
    stop();
    hovered = href;
    if (!href) return;
    if (href === current) clearTimeout(leave);
    timer = setTimeout(() => {
      if (slow()) ahead(hovered, 1);
    }, HOVER_MS);
    deep = setTimeout(() => deepen(hovered), PRERENDER_MS);
  }, opts);
  // A prerender the pointer leaves for good drops back to a prefetch.
  addEventListener('pointerout', (e) => {
    if (e.relatedTarget && safe(e.relatedTarget) === hovered) return;
    stop();
    if (hovered && hovered === current && level === 2) {
      clearTimeout(leave);
      leave = setTimeout(() => {
        if (level === 2 && hovered !== current) place(current, 1);
      }, LEAVE_MS);
    }
    hovered = '';
  }, opts);
  addEventListener('pointerdown', (e) => {
    if (!on || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
    stop();
    clearTimeout(leave);
    hovered = safe(e.target);
    ahead(hovered, 1);
    deepen(hovered);
  }, opts);

  // `next` turns it all on or off. With `href`, the browser process answers
  // whether that link may be prerendered: the pointer must still be on it. It
  // says too whether the link's site routes its own links.
  return (next, href, may, site) => {
    if (typeof href === 'string') {
      asking.delete(href);
      if (site) routing(false);
      if (may && on && href === hovered) ahead(href, 2);
      return;
    }
    on = !!next;
    if (!on) drop();
  };
})();
