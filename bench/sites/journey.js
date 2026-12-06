// One step of a site journey, run in the page: in tandem through `tandem.evaluate`,
// in Chrome through `Runtime.evaluate`, so both browsers take the same step.
//
// `action` is one entry of a site's `journey` in journeys.toml: { click }, { scroll },
// { press, on, times }, { expect } or { play }. It returns { ok, detail, url }. Clicks
// are the page's own `click()`, never a sign in, a form submit or an add to cart.
async (action) => {
  const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));
  const clip = (s, n) => (s || '').replace(/\s+/g, ' ').trim().slice(0, n);
  const visible = (el) => {
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) return false;
    return el.checkVisibility
      ? el.checkVisibility({ opacityProperty: true, visibilityProperty: true })
      : getComputedStyle(el).visibility !== 'hidden';
  };
  const first = (sel) => {
    try { return [...document.querySelectorAll(sel)].find(visible) || null; } catch (e) { return null; }
  };
  const out = { ok: true, detail: '', url: location.href };
  if (action.click) {
    const el = first(action.click);
    if (!el) return { ok: false, detail: 'nothing to click: ' + action.click, url: location.href };
    // A new tab would leave this one where it was.
    if (el.closest('a[target]')) el.closest('a[target]').removeAttribute('target');
    el.scrollIntoView({ block: 'center' });
    out.detail = 'clicked ' + clip(el.innerText || el.getAttribute('aria-label') || el.tagName, 60);
    el.click();
  } else if (action.scroll) {
    const before = scrollY;
    for (let i = 0; i < action.scroll; i++) {
      scrollBy(0, Math.round(innerHeight * 0.9));
      await sleep(400);
    }
    const room = document.documentElement.scrollHeight > innerHeight + 10;
    out.ok = scrollY > before || !room;
    out.detail = 'scrolled to ' + Math.round(scrollY) + ' of ' + document.documentElement.scrollHeight;
  } else if (action.press) {
    const el = (action.on && first(action.on)) || document.activeElement || document.body;
    if (el.focus) el.focus();
    const codes = { ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40, PageDown: 34, ' ': 32 };
    for (let i = 0; i < (action.times || 1); i++) {
      for (const type of ['keydown', 'keyup']) {
        el.dispatchEvent(new KeyboardEvent(type, { key: action.press, code: action.press,
          keyCode: codes[action.press] || 0, which: codes[action.press] || 0, bubbles: true, cancelable: true }));
      }
      await sleep(150);
    }
    out.detail = 'pressed ' + action.press + ' on ' + el.tagName.toLowerCase();
  } else if (action.expect) {
    const missing = action.expect.filter((sel) => !first(sel));
    out.ok = missing.length === 0;
    out.detail = out.ok ? 'showed ' + action.expect.join(', ') : 'missing ' + missing.join(', ');
  } else if (action.play) {
    const all = [...document.querySelectorAll(action.play)];
    const v = all.filter(visible)
      .sort((a, b) => b.clientWidth * b.clientHeight - a.clientWidth * a.clientHeight)[0] || all[0];
    if (!v) return { ok: false, detail: 'no ' + action.play + ' on the page', url: location.href };
    const start = v.currentTime;
    if (v.paused) {
      v.muted = true;
      try { await Promise.race([v.play(), sleep(4000)]); } catch (e) { out.detail = clip(e.name + ': ' + e.message, 100) + '. '; }
    }
    await sleep(2500);
    out.ok = v.currentTime > start + 0.2;
    out.detail += (out.ok ? 'played to ' : 'stuck at ') + v.currentTime.toFixed(1) + ' s';
  } else {
    return { ok: false, detail: 'an empty step', url: location.href };
  }
  out.url = location.href;
  return out;
}
