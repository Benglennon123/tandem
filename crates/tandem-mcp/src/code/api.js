// The `tandem` object agents call in code mode. `api.d.ts` declares it.
// Each method but `find` is one call into the broker, through `api.rs`. A recipe run
// also has `params` and `tab` as globals.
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
        found.push(node);
      }
      for (const child of node.children ?? []) visit(child);
    };
    if (root?.nodes) root.nodes.forEach(visit);
    else if (root) visit(root);
    return found;
  };

  Object.defineProperty(globalThis, 'tandem', {
    enumerable: true,
    value: Object.freeze({
      openTab: () => call('openTab'),
      listTabs: () => call('listTabs'),
      navigate: (tab, target) => call('navigate', tab, target),
      // A snapshot returned whole comes back as its text: the nodes are for code.
      snapshot: (tab, options) => {
        const shot = call('snapshot', tab, options);
        const { text, truncated } = shot;
        return Object.defineProperty(shot, 'toJSON', { value: () => ({ text, truncated }) });
      },
      find,
      locate: (tab, locator) => call('locate', tab, locator),
      click: (tab, target, options) => call('click', tab, target, options),
      hover: (tab, ref) => call('hover', tab, ref),
      drag: (tab, from, to) => call('drag', tab, from, to),
      scroll: (tab, options) => call('scroll', tab, options),
      typeText: (tab, ref, text, options) => call('typeText', tab, ref, text, options),
      pressKey: (tab, key, options) => call('pressKey', tab, key, options),
      fillForm: (tab, fields) => call('fillForm', tab, Object.entries(fields ?? {})),
      selectOption: (tab, ref, values) => call('selectOption', tab, ref, values),
      uploadFile: (tab, ref, paths) => call('uploadFile', tab, ref, paths),
      requestHuman: (tab, reason) => call('requestHuman', tab, reason),
      handBack: (tab) => call('handBack', tab),
      waitFor: (tab, condition) => call('waitFor', tab, condition),
      closeTab: (tab) => call('closeTab', tab),
      listHumanTabs: () => call('listHumanTabs'),
      takeTab: (tab) => call('takeTab', tab),
      releaseTab: (tab) => call('releaseTab', tab),
      readDownload: (id) => call('readDownload', id),
      handleDialog: (tab, accept, text) => call('handleDialog', tab, accept, text),
      screenshot: (tab, options) => call('screenshot', tab, options),
      evaluate: (tab, script, ...args) =>
        call('evaluate', tab, typeof script === 'function' ? { function: String(script) } : { expression: script }, args),
    }),
  });
})();
