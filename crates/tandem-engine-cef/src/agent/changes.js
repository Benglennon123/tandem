// Notes where the page changed since the last read, so an action's result reads
// only that part of the accessibility tree. Runs in an isolated world: the page
// cannot see it, and it sees the page's DOM. `take()` answers 0 when nothing
// changed, a reason when the whole page must be read, or an array: the number of subtree
// roots, then those roots, then elements whose own node and child list changed.
// More than `most` places, and the whole page is read.
(() => {
  // A world keeps its tracker for the document's life. A new full read starts afresh.
  if (globalThis.__tandemChanges) return globalThis.__tandemChanges.reset();
  // A pointer, key or focus event marks the largest of the target and its three
  // nearest ancestors with at most this many elements, for what CSS shows on hover
  // or focus.
  const NEAR = 300;
  // Attributes that change what an image loads, never what it says.
  const QUIET_ATTRIBUTES = new Set(['src', 'srcset', 'sizes', 'loading', 'decoding', 'fetchpriority']);
  const subtrees = new Set();
  const nodes = new Set();
  // Why the whole page must be read, if it must.
  let all = '';
  const values = new WeakMap();
  const watched = new WeakSet();
  const observer = new MutationObserver(note);
  const options = { subtree: true, childList: true, attributes: true, characterData: true };

  const watch = (root) => {
    if (watched.has(root)) return;
    watched.add(root);
    observer.observe(root, options);
    shadows(root);
  };
  // Open shadow roots are trees of their own. Closed ones cannot be seen from here.
  const shadows = (root) => {
    if (root.shadowRoot) watch(root.shadowRoot);
    if (root.querySelectorAll) for (const el of root.querySelectorAll('*')) if (el.shadowRoot) watch(el.shadowRoot);
  };
  const parent = (n) => (n.parentNode && n.parentNode.nodeType === 11 ? n.parentNode.host : n.parentElement);
  const elementOf = (n) => (n.nodeType === 1 ? n : n.nodeType === 11 ? n.host : parent(n));
  const top = (el) => el === document.documentElement || el === document.head;
  const subtree = (el) => {
    if (!el) return;
    if (top(el) || el === document.body) all ||= `a change to all of ${el.nodeName}`;
    else subtrees.add(el);
  };
  const node = (el) => {
    if (!el) return;
    if (top(el)) all ||= `a change to ${el.nodeName}`;
    else nodes.add(el);
  };
  const quiet = (n) =>
    n.nodeType === 8 ||
    (n.nodeType === 3 && !n.data.trim()) ||
    /^(SCRIPT|NOSCRIPT|TEMPLATE|META|TITLE|BASE)$/.test(n.nodeName);
  const styling = (n) =>
    !!n && (n.nodeName === 'STYLE' || (n.nodeName === 'LINK' && /stylesheet/i.test(n.rel || '')));
  const inHead = (n) => !!document.head && document.head.contains(n);

  function note(records) {
    for (const r of records) {
      const t = r.target;
      const moved = [...r.addedNodes, ...r.removedNodes];
      if (t.nodeType === 9 || styling(t) || styling(t.parentNode) || moved.some(styling)) {
        all ||= 'a change of style';
        continue;
      }
      // The head shows nothing but its styles.
      if (inHead(t)) continue;
      if (r.type === 'childList') {
        const added = [...r.addedNodes].filter((n) => !quiet(n));
        if (!added.length && !r.removedNodes.length) continue;
        node(elementOf(t));
        for (const n of added) {
          if (n.nodeType !== 1) continue;
          subtree(n);
          shadows(n);
        }
      } else if (r.type === 'attributes') {
        if (QUIET_ATTRIBUTES.has(r.attributeName)) continue;
        // A modal dialog makes the rest of the page inert.
        if (t.nodeName === 'DIALOG') all ||= 'a dialog';
        subtree(t);
        node(parent(t));
      } else {
        subtree(elementOf(t));
      }
    }
  }

  const near = (el) => {
    // A large element only changes its own state, such as `focused`.
    if (el.getElementsByTagName('*').length > NEAR) return node(el);
    let pick = el;
    for (let up = el, i = 0; up && i < 3; i++) {
      up = parent(up);
      if (!up || top(up) || up === document.body) break;
      if (up.getElementsByTagName('*').length > NEAR) break;
      pick = up;
    }
    subtree(pick);
  };
  const touched = (e) => {
    const target = e.composedPath ? e.composedPath()[0] : e.target;
    const el = target && elementOf(target);
    if (el && el.isConnected) near(el);
  };
  for (const type of [
    'mouseover', 'mouseout', 'mousedown', 'click', 'focusin', 'focusout', 'keydown',
    'input', 'change', 'toggle', 'select', 'reset', 'transitionend', 'animationend',
  ]) {
    addEventListener(type, touched, { capture: true, passive: true });
  }

  // A script can set a field's value with no event and no mutation.
  const fields = (mark) => {
    for (const f of document.querySelectorAll('input, textarea, select')) {
      const now = `${f.value}\u0000${f.checked}\u0000${f.selectedIndex}`;
      const was = values.get(f);
      values.set(f, now);
      if (mark && was !== undefined && was !== now) subtree(f);
    }
  };

  // Names that come from elsewhere on the page: `aria-labelledby`, `label for`.
  const referrers = (dirty) => {
    const within = (el) => !!el && dirty.some((d) => d.contains(el) || el.contains(d));
    const ids = (el, attr) => (el.getAttribute(attr) || '').split(/\s+/).filter(Boolean);
    const attrs = ['aria-labelledby', 'aria-describedby', 'aria-owns', 'aria-activedescendant'];
    for (const el of document.querySelectorAll(attrs.map((a) => `[${a}]`).join(','))) {
      if (attrs.some((a) => ids(el, a).some((id) => within(document.getElementById(id))))) subtree(el);
    }
    for (const label of document.querySelectorAll('label[for]')) {
      if (within(label) && label.control) subtree(label.control);
    }
  };

  const clear = () => {
    subtrees.clear();
    nodes.clear();
    all = '';
  };
  const reset = () => {
    observer.takeRecords();
    clear();
    fields(false);
  };

  const take = (most) => {
    note(observer.takeRecords());
    fields(true);
    if (!all && subtrees.size + nodes.size > 0) referrers([...subtrees, ...nodes]);
    const count = subtrees.size + nodes.size;
    const whole = all || (count > most * 4 ? `${count} changes` : '');
    const roots = [...subtrees].filter((el) => el.isConnected);
    const owners = [...nodes].filter((el) => el.isConnected);
    clear();
    if (whole) return whole;
    const kept = roots.filter((el) => !roots.some((o) => o !== el && o.contains(el)));
    const rest = owners.filter((el) => !kept.some((o) => o.contains(el)));
    if (kept.length + rest.length > most) return `${kept.length + rest.length} changed places`;
    if (!kept.length && !rest.length) return 0;
    return [kept.length, ...kept, ...rest];
  };

  watch(document);
  fields(false);
  globalThis.__tandemChanges = { take, reset };
})();
