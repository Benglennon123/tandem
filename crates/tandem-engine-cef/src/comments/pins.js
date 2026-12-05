// The human's comment pins, drawn over the page while comment mode is on. Runs in an
// isolated world after locate.js, so the page's scripts never see this code. The pins
// sit in a closed shadow root, hidden from assistive tech and agents' snapshots, and
// never take a click. `hide(on)` keeps them out of a screenshot. `__tandemPins.set(pins)` places them and returns the IDs it
// found. `found()` says again, for pages that change. `select(id)` scrolls one into
// view and outlines its element. `clear()` takes everything away.
(() => {
  if (globalThis.__tandemPins) return;
  let host = null;
  let root = null;
  let pins = [];
  let selected = null;
  let frame = 0;
  const found = new Map();

  const ensure = () => {
    if (host && host.isConnected) return;
    host = document.createElement('tandem-comment-pins');
    host.setAttribute('aria-hidden', 'true');
    host.inert = true;
    host.style.cssText = 'all:initial;position:absolute;left:0;top:0;width:0;height:0;' +
      'z-index:2147483647;pointer-events:none;';
    root = host.attachShadow({ mode: 'closed' });
    root.innerHTML = `<style>
      .pin { position: absolute; min-width: 20px; height: 20px; padding: 0 6px; box-sizing: border-box;
        border-radius: 10px; font: 500 11px/20px Geist, -apple-system, system-ui, sans-serif;
        text-align: center; box-shadow: 0 0 0 1.5px var(--ring); background: var(--fill); color: var(--text); }
      .box { position: absolute; border: 2px solid var(--line); border-radius: 4px; box-sizing: border-box; }
      @media (prefers-reduced-motion: no-preference) { .pin { transition: opacity 120ms ease-out; } }
    </style>`;
    document.documentElement.appendChild(host);
  };

  const element = (p) => {
    const kept = found.get(p.id);
    if (kept && kept.isConnected && tandemShown(kept)) return kept;
    const el = tandemLocate(p.target);
    if (el) found.set(p.id, el); else found.delete(p.id);
    return el;
  };

  const draw = () => {
    frame = 0;
    if (!pins.length) return;
    ensure();
    root.querySelectorAll('.pin, .box').forEach((n) => n.remove());
    for (const p of pins) {
      const el = element(p);
      if (!el) continue;
      const r = tandemDocRect(el);
      const pin = document.createElement('div');
      pin.className = 'pin';
      pin.textContent = p.label;
      pin.style.setProperty('--fill', p.fill);
      pin.style.setProperty('--text', p.text);
      pin.style.setProperty('--ring', p.ring);
      pin.style.left = `${Math.max(0, r.x + r.width - 10)}px`;
      pin.style.top = `${Math.max(0, r.y - 10)}px`;
      root.appendChild(pin);
      if (p.id === selected) {
        const box = document.createElement('div');
        box.className = 'box';
        box.style.setProperty('--line', p.fill);
        Object.assign(box.style, {
          left: `${r.x - 3}px`, top: `${r.y - 3}px`,
          width: `${r.width + 6}px`, height: `${r.height + 6}px`,
        });
        root.appendChild(box);
      }
    }
  };
  const later = () => { if (!frame) frame = requestAnimationFrame(draw); };

  addEventListener('scroll', later, { capture: true, passive: true });
  addEventListener('resize', later, { passive: true });
  new ResizeObserver(later).observe(document.documentElement);
  new MutationObserver((list) => {
    if (list.some((m) => m.target !== host)) later();
  }).observe(document.documentElement, { subtree: true, childList: true, attributes: true });

  const ids = () => pins.filter((p) => element(p)).map((p) => p.id);
  globalThis.__tandemPins = {
    set(next) { pins = next; draw(); return ids(); },
    found: ids,
    select(id) {
      selected = id;
      const p = pins.find((x) => x.id === id);
      const el = p && element(p);
      if (el) {
        const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
        el.scrollIntoView({ block: 'center', behavior: still ? 'auto' : 'smooth' });
      }
      later();
      return !!el;
    },
    hide(on) { if (host) host.style.display = on ? 'none' : ''; },
    clear() { pins = []; selected = null; found.clear(); if (host) host.remove(); host = null; },
  };
})();
