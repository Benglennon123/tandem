// The `tandem` object agents call in code mode. `api.d.ts` declares it.
// Each method but `find` is one call into the broker, through `api.rs`.
'use strict';
(() => {
  const call = (op, ...args) => __codeMode.call(op, args);

  const find = (root, query = {}) => {
    const name = query.name?.toLowerCase();
    const found = [];
    const visit = (node) => {
      if (
        (query.role === undefined || node.role === query.role) &&
        (name === undefined || (node.name ?? '').toLowerCase().includes(name))
      ) {
        const { children, ...rest } = node;
        found.push(rest);
      }
      for (const child of node.children ?? []) visit(child);
    };
    if (root) visit(root.root ?? root);
    return found;
  };

  Object.defineProperty(globalThis, 'tandem', {
    enumerable: true,
    value: Object.freeze({
      openTab: (options) => call('openTab', options ?? {}),
      listTabs: () => call('listTabs'),
      navigate: (tab, url) => call('navigate', tab, url),
      snapshot: (tab) => call('snapshot', tab),
      find,
      click: (tab, nodeRef) => call('click', tab, nodeRef),
      typeText: (tab, nodeRef, text) => call('typeText', tab, nodeRef, text),
      requestHuman: (tab, reason) => call('requestHuman', tab, reason),
      handBack: (tab) => call('handBack', tab),
      escalate: (tab) => call('escalate', tab),
    }),
  });
})();
