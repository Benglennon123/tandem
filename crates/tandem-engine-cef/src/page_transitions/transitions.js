// tandem page transitions. Runs in each main frame of the human's tabs before
// the page's scripts. Turns on cross-document View Transitions for the page's
// own origin, and names the direction so the style sheet can move the page
// forward or back. See crates/tandem-engine-cef/src/page_transitions/mod.rs.
(() => {
  const K = Symbol.for('tandem.page_transitions');
  if (globalThis[K]) return;
  globalThis[K] = true;
  let sheet;
  try {
    sheet = new CSSStyleSheet();
    sheet.replaceSync(__CSS__);
  } catch (e) {
    return;
  }
  const add = () => {
    try {
      const d = document;
      if (!d.adoptedStyleSheets.includes(sheet)) d.adoptedStyleSheets = [...d.adoptedStyleSheets, sheet];
    } catch (e) {}
  };
  add();
  document.addEventListener('DOMContentLoaded', add, { once: true });
  addEventListener('pagereveal', (e) => {
    const vt = e.viewTransition;
    if (!vt) return;
    // A page that names its own transitions keeps them.
    if (vt.types && vt.types.size > 0) return;
    // A page nobody sees draws no frames, so its transition would never end and
    // its overlay would take every click. Skip it, and never let one outlast
    // __LIMIT_MS__ ms, even if frames stop halfway.
    if (document.visibilityState !== 'visible') {
      vt.skipTransition();
      return;
    }
    const limit = setTimeout(() => vt.skipTransition(), __LIMIT_MS__);
    // While it moves, every click lands on the root. A press ends the move at
    // once, so the next one reaches the page.
    const press = () => vt.skipTransition();
    addEventListener('pointerdown', press, { capture: true, once: true });
    vt.finished.finally(() => {
      clearTimeout(limit);
      removeEventListener('pointerdown', press, { capture: true });
    });
    let back = false;
    try {
      const a = navigation.activation;
      back = a.navigationType === 'traverse' && !!a.from && a.entry.index < a.from.index;
    } catch (e) {}
    try {
      vt.types.add(back ? 'tandem-back' : 'tandem-forward');
    } catch (e) {}
  });
})();
