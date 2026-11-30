// Finds the steps of a shown form that are not shown yet, such as a wizard's later
// pages, and their fields. The accessibility tree leaves hidden nodes out, so this
// reads the DOM. Returns [{ title, fields: [{ label, kind, options }] }], `steps::render`
// turns it into text.
(() => {
  const clip = (s, n) => {
    s = (s || '').replace(/\s+/g, ' ').trim();
    return s.length > n ? s.slice(0, n - 1) + '…' : s;
  };
  const shown = (el) => (el.checkVisibility ? el.checkVisibility() : el.offsetParent !== null);
  const byId = (ids) =>
    (ids || '').split(/\s+/).map((id) => document.getElementById(id)?.textContent || '').join(' ');
  const FIELD = 'input:not([type=hidden]):not([type=submit]):not([type=button]):not([type=reset]):not([type=image]),select,textarea';
  const STEP = 'section,fieldset,[data-step],[role=tabpanel],.step';

  const label = (el) =>
    clip(
      el.getAttribute('aria-label') ||
        byId(el.getAttribute('aria-labelledby')) ||
        (el.labels && el.labels[0] ? el.labels[0].textContent : '') ||
        el.getAttribute('placeholder') ||
        el.getAttribute('name') ||
        '',
      60,
    );
  const legend = (el) => {
    const set = el.closest('fieldset,[role=radiogroup],[role=group]');
    const l = set && set.querySelector('legend');
    return clip(set ? set.getAttribute('aria-label') || (l ? l.textContent : '') : '', 60);
  };

  const field = (el, seen) => {
    const tag = el.tagName.toLowerCase();
    const kind = tag === 'input' ? (el.getAttribute('type') || 'text').toLowerCase() : tag;
    if (kind === 'radio' || kind === 'checkbox') {
      const name = el.getAttribute('name');
      const peers = name && el.form ? [...el.form.querySelectorAll(`input[name="${CSS.escape(name)}"]`)] : [el];
      if (kind === 'radio' || peers.length > 1) {
        if (seen.has(name)) return null;
        seen.add(name);
        return { label: legend(el) || clip(name, 60), kind, options: peers.map(label) };
      }
    }
    const f = { label: label(el), kind };
    if (tag === 'select') {
      // A placeholder such as "Choose" has no value.
      const opts = [...el.options].filter((o) => o.value !== '' && !o.disabled);
      f.options = opts.slice(0, 12).map((o) => clip(o.textContent, 40));
      if (opts.length > 12) f.options.push(`+${opts.length - 12}`);
    }
    return f;
  };

  const steps = [];
  for (const form of document.querySelectorAll('form')) {
    if (!shown(form)) continue;
    const seen = new Set();
    const byStep = new Map();
    for (const el of form.querySelectorAll(FIELD)) {
      if (shown(el)) continue;
      // The outermost hidden box inside the form is the step.
      let box = null;
      for (let b = el.closest(STEP); b && form.contains(b) && b !== form; b = b.parentElement?.closest(STEP)) {
        if (!shown(b)) box = b;
      }
      if (!box) continue;
      const f = field(el, seen);
      if (!f) continue;
      if (!byStep.has(box)) {
        const h = box.querySelector('h1,h2,h3,h4,legend');
        byStep.set(box, { title: clip(box.getAttribute('aria-label') || (h ? h.textContent : ''), 60), fields: [] });
      }
      byStep.get(box).fields.push(f);
    }
    steps.push(...byStep.values());
  }
  return steps;
})()
