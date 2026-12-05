// Finds a comment's element again, and describes one for a new comment. Shared by the
// human's comment mode and an agent's page. Defines `tandemLocate(target)` and
// `tandemDescribe(element)` in the world it runs in. Reads the page, never changes it.
const tandemNorm = (s) => (s || '').replace(/\s+/g, ' ').trim();
const tandemOwn = (el) => tandemNorm(el.innerText || el.textContent).slice(0, 120);
const tandemDocRect = (el) => {
  const r = el.getBoundingClientRect();
  return { x: r.left + scrollX, y: r.top + scrollY, width: r.width, height: r.height };
};
const tandemShown = (el) => {
  const r = el.getBoundingClientRect();
  return r.width > 0 || r.height > 0;
};

function tandemLocate(t) {
  const near = (els) => {
    if (els.length <= 1) return els[0] || null;
    const mid = (r) => [r.x + r.width / 2, r.y + r.height / 2];
    const [tx, ty] = mid(t.rect || { x: 0, y: 0, width: 0, height: 0 });
    let best = null;
    let far = Infinity;
    for (const el of els) {
      const [x, y] = mid(tandemDocRect(el));
      const d = Math.hypot(x - tx, y - ty);
      if (d < far) { far = d; best = el; }
    }
    return best;
  };
  const tag = (t.tag || '*').toLowerCase();
  try {
    const el = t.css ? document.querySelector(t.css) : null;
    if (el && el.tagName.toLowerCase() === tag && tandemShown(el)) return el;
  } catch (_) {}
  const all = () => [...document.getElementsByTagName(tag)].filter(tandemShown);
  if (t.text) {
    const els = all().filter((el) => tandemOwn(el) === t.text);
    if (els.length) return near(els);
  }
  if (t.name) {
    const names = (el) => [
      el.getAttribute('aria-label'), el.getAttribute('title'), el.getAttribute('alt'),
      el.getAttribute('placeholder'), tandemOwn(el),
    ];
    const els = all().filter((el) => names(el).some((v) => tandemNorm(v) === t.name));
    if (els.length) return near(els);
  }
  return null;
}

function tandemDescribe(el) {
  const esc = (s) => (window.CSS && CSS.escape ? CSS.escape(s) : s);
  const unique = (sel) => {
    try { return document.querySelectorAll(sel).length === 1; } catch (_) { return false; }
  };
  const stable = (id) => /^[A-Za-z][\w-]*$/.test(id) && !/\d{4,}/.test(id);
  const step = (node) => {
    const tag = node.tagName.toLowerCase();
    if (node.id && stable(node.id) && unique('#' + esc(node.id))) return { sel: '#' + esc(node.id), done: true };
    for (const attr of ['data-testid', 'data-test', 'data-cy', 'name']) {
      const v = node.getAttribute(attr);
      if (v) {
        const sel = `${tag}[${attr}="${v.replace(/"/g, '\\"')}"]`;
        if (unique(sel)) return { sel, done: true };
      }
    }
    const parent = node.parentElement;
    if (!parent) return { sel: tag, done: true };
    const same = [...parent.children].filter((c) => c.tagName === node.tagName);
    const sel = same.length > 1 ? `${tag}:nth-of-type(${same.indexOf(node) + 1})` : tag;
    return { sel, done: false };
  };
  const parts = [];
  for (let node = el; node && node.nodeType === 1 && parts.length < 12; node = node.parentElement) {
    const { sel, done } = step(node);
    parts.unshift(sel);
    if (done || node === document.body) break;
  }
  const r = el.getBoundingClientRect();
  return {
    css: parts.join(' > '),
    tag: el.tagName.toLowerCase(),
    text: tandemOwn(el),
    rect: tandemDocRect(el),
    view: { x: r.left, y: r.top, width: r.width, height: r.height },
    viewport: { width: innerWidth, height: innerHeight },
  };
}
