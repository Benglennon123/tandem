// The `tandem` object agents call in code mode. `api.d.ts` declares it.
// Each method but `find` is one call into the broker, through `api.rs`. A recipe run
// also has `params` and `tab` as globals. A page method's tab may be left out: it is
// sent as null, and `target.rs` fills in the agent's current tab.
'use strict';
(() => {
  const call = (op, ...args) => __codeMode.call(op, args);
  const TAB = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
  const isTab = (v) => v == null || (typeof v === 'string' && TAB.test(v));
  const withTab = (args) => (isTab(args[0]) ? args : [null, ...args]);
  const page = (op, ...args) => call(op, ...withTab(args));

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
      navigate: (...a) => page('navigate', ...a),
      // A snapshot returned whole comes back as its text: the nodes are for code.
      snapshot: (...a) => {
        const shot = page('snapshot', ...a);
        const { text, truncated } = shot;
        return Object.defineProperty(shot, 'toJSON', { value: () => ({ text, truncated }) });
      },
      find,
      locate: (...a) => page('locate', ...a),
      click: (...a) => page('click', ...a),
      hover: (...a) => page('hover', ...a),
      drag: (...a) => page('drag', ...a),
      scroll: (...a) => page('scroll', ...a),
      typeText: (...a) => page('typeText', ...a),
      pressKey: (...a) => page('pressKey', ...a),
      fillForm: (...a) => {
        const [tab, fields] = withTab(a);
        return call('fillForm', tab, Object.entries(fields ?? {}));
      },
      selectOption: (...a) => page('selectOption', ...a),
      uploadFile: (...a) => page('uploadFile', ...a),
      requestHuman: (...a) => page('requestHuman', ...a),
      addSiteRule: (...a) => page('addSiteRule', ...a),
      removeSiteRule: (...a) => page('removeSiteRule', ...a),
      handBack: (...a) => page('handBack', ...a),
      waitFor: (...a) => page('waitFor', ...a),
      closeTab: (...a) => page('closeTab', ...a),
      listHumanTabs: () => call('listHumanTabs'),
      takeTab: (tab) => call('takeTab', tab),
      releaseTab: (tab) => call('releaseTab', tab),
      readDownload: (id) => call('readDownload', id),
      handleDialog: (...a) => page('handleDialog', ...a),
      screenshot: (...a) => page('screenshot', ...a),
      evaluate: (...a) => {
        const [tab, script, ...args] = withTab(a);
        return call('evaluate', tab, typeof script === 'function' ? { function: String(script) } : { expression: script }, args);
      },
      previewTailor: (...a) => page('previewTailor', ...a),
      proposeTailor: (...a) => page('proposeTailor', ...a),
      listTailors: (...a) => page('listTailors', ...a),
      comments: (o) => call('comments', o ?? {}),
      openComment: (id) => call('openComment', id),
      resolveComment: (id, reply) => call('resolveComment', id, reply),
      addComment: (...a) => page('addComment', ...a),
    }),
  });
})();
