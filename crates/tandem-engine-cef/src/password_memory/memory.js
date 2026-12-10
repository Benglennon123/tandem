// Remembers which fields of this document were password fields, so one the human
// revealed with "Show password" is still known as one. Evaluates to functions only
// tandem holds. Nothing is added to the page. See password_memory/mod.rs.
(() => {
  const seen = new WeakSet();
  // A framework may put a new text field in the password field's place.
  const names = new Set();
  const ids = new Set();
  const note = (root) => {
    for (const field of root.querySelectorAll('input[type="password" i]')) {
      seen.add(field);
      if (field.name) names.add(field.name);
      if (field.id) ids.add(field.id);
    }
  };
  const focused = () => {
    const path = [];
    let at = document.activeElement;
    for (; at && at.shadowRoot; at = at.shadowRoot.activeElement) path.push(at.shadowRoot);
    return { at, path };
  };
  const was = (el) =>
    el instanceof HTMLInputElement &&
    (seen.has(el) || (el.type === "text" && (names.has(el.name) || ids.has(el.id))));
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
  const clear = (root) => {
    let cleared = 0;
    for (const el of root.querySelectorAll("*")) {
      if (el.shadowRoot) cleared += clear(el.shadowRoot);
      if (!was(el) || el.value === "") continue;
      setter.call(el, "");
      el.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
      el.dispatchEvent(new Event("change", { bubbles: true }));
      cleared += 1;
    }
    return cleared;
  };
  return (what) => {
    if (what === "clear") return clear(document);
    const { at, path } = focused();
    if (what === "focused") return was(at) ? 1 : 0;
    for (const root of [document, ...path]) note(root);
    return 0;
  };
})()
