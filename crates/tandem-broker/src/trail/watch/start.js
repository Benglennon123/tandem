// Runs just before an agent's script, in the same task, to watch what it does.
// It keeps no field values once the script ends, and sends none back. See ADR 0041.
(() => {
  const K = Symbol.for('tandem.watch');
  if (window[K]) window[K].stop();
  const FIELDS = 'input,textarea,select';
  const value = (el) => (el.type === 'checkbox' || el.type === 'radio' ? String(el.checked) : el.value);
  const fields = new Map();
  for (const el of document.querySelectorAll(FIELDS)) fields.set(el, value(el));
  const w = {
    fields, value, FIELDS,
    href: location.href, y: scrollY,
    clicks: [], edited: new Set(), submits: 0, changed: false,
  };
  const onClick = (e) => {
    // A click on a label clicks its control too: one click.
    const last = w.clicks[w.clicks.length - 1];
    if (last?.tagName === 'LABEL' && last.control === e.target) return;
    if (w.clicks.length < 50) w.clicks.push(e.target);
  };
  const onInput = (e) => { if (w.edited.size < 50) w.edited.add(e.target); };
  const onSubmit = () => { w.submits += 1; };
  const on = [['click', onClick], ['input', onInput], ['change', onInput], ['submit', onSubmit]];
  for (const [type, fn] of on) addEventListener(type, fn, true);
  const mo = new MutationObserver(() => {});
  mo.observe(document, { subtree: true, childList: true, attributes: true, characterData: true });
  // Runs once the script's synchronous part ends. Only changes made in that part
  // count: later ones may be the page's own.
  queueMicrotask(() => { w.changed = mo.takeRecords().length > 0; mo.disconnect(); });
  w.stop = () => {
    for (const [type, fn] of on) removeEventListener(type, fn, true);
    mo.disconnect();
    delete window[K];
  };
  Object.defineProperty(window, K, { value: w, configurable: true });
})();
