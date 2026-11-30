// Runs after an agent's script, and says what it did: names and counts, never a
// field's value. See ADR 0041.
(() => {
  const w = window[Symbol.for('tandem.watch')];
  if (!w) return { gone: true, href: location.href };
  w.stop();
  const ROLES = { A: 'link', BUTTON: 'button', SELECT: 'combobox', TEXTAREA: 'textbox', SUMMARY: 'button', IMG: 'image' };
  const INPUTS = { checkbox: 'checkbox', radio: 'radio', button: 'button', submit: 'button', reset: 'button', range: 'slider', search: 'searchbox' };
  const line = (t) => (t || '').trim().split('\n')[0].replace(/\s+/g, ' ').slice(0, 80);
  const named = (el) => {
    const target = el.closest?.('a,button,input,select,textarea,summary,label,[role]') || el;
    const by = (id) => document.getElementById(id)?.innerText;
    const labelled = target.getAttribute?.('aria-labelledby')?.split(' ').map(by).join(' ');
    const name = line(target.getAttribute?.('aria-label'))
      || line(labelled)
      || line(target.labels?.[0]?.innerText)
      || (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.tagName === 'SELECT'
        ? line(target.placeholder) || line(target.name)
        : line(target.innerText) || line(target.value))
      || line(target.title) || line(target.alt);
    const role = target.getAttribute?.('role')
      || (target.tagName === 'INPUT' ? INPUTS[target.type] || 'textbox' : ROLES[target.tagName])
      || (target.isContentEditable ? 'textbox' : 'generic');
    return { role, name };
  };
  const filled = new Set();
  for (const el of document.querySelectorAll(w.FIELDS)) {
    if (w.fields.has(el) && w.fields.get(el) !== w.value(el)) filled.add(el);
  }
  for (const el of w.edited) if (el.isConnected) filled.add(el);
  // A box ticked by a click reads as the click.
  for (const el of w.clicks) {
    filled.delete(el);
    if (el.control) filled.delete(el.control);
  }
  return {
    href: location.href,
    was: w.href,
    dy: scrollY - w.y,
    clicked: w.clicks.map(named),
    filled: [...filled].slice(0, 50).map(named),
    submitted: w.submits,
    changed: w.changed,
  };
})()
