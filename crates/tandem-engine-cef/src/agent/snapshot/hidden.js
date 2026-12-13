// Finds text a person cannot see, so a snapshot leaves it out and a page cannot hide
// instructions for the agent in it. Runs in an isolated world, so the page cannot
// change what it sees. Returns the outermost elements whose text is hidden by:
// near-zero opacity, a transparent or background-colored text color, a font under
// 4px, a `clip-path` inset of half or more, a clip where no scrolling can show it,
// or a place left of or above the page. Text hidden only for screen readers
// (clipped to 1px, or off the page) is kept when short, such as a price or "opens in
// a new tab". What the accessibility tree already drops, such as `display: none`, is
// skipped. A guess about the background never hides text: a background image, or a
// positioned box, makes it unknown.
(() => {
  const MOST = 1000;
  const SHORT = 40;
  const out = [];
  const docLeft = -window.scrollX;
  const docTop = -window.scrollY;

  // [r, g, b, a] from a computed color, or null for a color it cannot read.
  const rgba = (s) => {
    const m = /^rgba?\(([^)]+)\)$/.exec(s);
    if (!m) return null;
    const p = m[1].split(/[ ,/]+/).filter(Boolean).map(Number);
    return p.length >= 3 ? [p[0], p[1], p[2], p.length > 3 ? p[3] : 1] : null;
  };
  const luminance = ([r, g, b]) => {
    const c = [r, g, b].map((v) => {
      v /= 255;
      return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
  };
  const contrast = (a, b) => {
    const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p);
    return (x + 0.05) / (y + 0.05);
  };
  const clips = (cs) => cs.overflowX !== 'visible' || cs.overflowY !== 'visible' || cs.clip !== 'auto';
  const insetHalf = (cs) => /inset\(\s*(50|[5-9]\d|100)%/.test(cs.clipPath);

  // The element's own non-blank text, joined.
  const ownText = (el) => {
    let s = '';
    for (const n of el.childNodes) if (n.nodeType === 3) s += n.data;
    return s.trim();
  };
  // The rects of its own text, after transforms.
  const textRects = (el) => {
    const rects = [];
    for (const n of el.childNodes) {
      if (n.nodeType !== 3 || !n.data.trim()) continue;
      const range = document.createRange();
      range.selectNodeContents(n);
      rects.push(...range.getClientRects());
    }
    return rects;
  };
  const meets = (r, box) =>
    r.right > box.left && r.left < box.right && r.bottom > box.top && r.top < box.bottom;

  // Why `el`'s own text is hidden: 'always', 'reader' for a screen reader's text, or
  // ''. `bg` is the color behind it, or null if unknown. `box` is the clip it is in.
  const why = (el, cs, bg, box) => {
    if (parseFloat(cs.fontSize) < 4) return 'always';
    const color = rgba(cs.color);
    const fill = rgba(cs.webkitTextFillColor);
    const ink = fill && fill[3] > 0 ? fill : color;
    if (ink && cs.backgroundClip !== 'text') {
      if (ink[3] === 0) return 'always';
      if (bg && ink[3] === 1 && contrast(ink, bg) < 1.2) return 'always';
    }
    const rects = textRects(el);
    if (!rects.length) return '';
    if (rects.every((t) => t.width < 1 || t.height < 1)) return 'always';
    if (rects.every((t) => t.right <= docLeft || t.bottom <= docTop)) return 'reader';
    if (box && rects.every((t) => !meets(t, box))) return 'always';
    return '';
  };
  // Hides `el` if its text is long enough to matter, for a screen reader's text.
  const reader = (el) => {
    if (el.textContent.trim().length > SHORT) out.push(el);
  };
  const intersect = (a, b) =>
    a
      ? {
          left: Math.max(a.left, b.left),
          top: Math.max(a.top, b.top),
          right: Math.min(a.right, b.right),
          bottom: Math.min(a.bottom, b.bottom),
        }
      : b;

  const visit = (el, opacity, bg, box) => {
    if (out.length >= MOST) return;
    if (!el.checkVisibility({ visibilityProperty: true, contentVisibilityAuto: true })) return;
    const cs = getComputedStyle(el);
    opacity *= parseFloat(cs.opacity);
    const positioned = cs.position === 'absolute' || cs.position === 'fixed';
    // A positioned box may sit over anything, and escapes most clips.
    if (positioned) {
      bg = null;
      box = null;
    }
    const own = rgba(cs.backgroundColor);
    if (cs.backgroundImage !== 'none') bg = null;
    else if (own && own[3] === 1) bg = own;
    else if (own && own[3] > 0) bg = null;
    // Hidden with all it holds.
    if (opacity < 0.1 || insetHalf(cs)) {
      if (el.textContent.trim()) out.push(el);
      return;
    }
    const clipping = clips(cs) && cs.display !== 'contents';
    const rect = clipping ? el.getBoundingClientRect() : null;
    if (rect && (rect.width <= 1 || rect.height <= 1)) return reader(el);
    // What scrolling can show is not hidden, so a clip covers its whole scroll area.
    if (rect) {
      const left = rect.left - el.scrollLeft;
      const top = rect.top - el.scrollTop;
      const area = {
        left,
        top,
        right: Math.max(rect.right, left + el.scrollWidth),
        bottom: Math.max(rect.bottom, top + el.scrollHeight),
      };
      box = intersect(box, area);
    }
    if (ownText(el)) {
      const reason = why(el, cs, bg, box);
      if (reason === 'always') return void out.push(el);
      if (reason === 'reader') return reader(el);
    }
    for (const child of el.children) visit(child, opacity, bg, box);
    if (el.shadowRoot) for (const child of el.shadowRoot.children) visit(child, opacity, bg, box);
  };

  const root = document.documentElement;
  if (!root) return out;
  // The canvas is white unless the page says otherwise.
  const page = [root, document.body].map((e) => e && rgba(getComputedStyle(e).backgroundColor));
  const known = page.find((c) => c && c[3] === 1);
  const dark = getComputedStyle(root).colorScheme.includes('dark');
  visit(root, 1, known || (dark ? null : [255, 255, 255, 1]), null);
  return out;
})()
