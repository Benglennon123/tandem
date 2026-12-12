// tandem's hook on the embedder of the DevTools page it docks beside a tab.
//
// Chromium gives any devtools:// page Chrome's own embedder bindings, so this
// DevTools is the frontend Chrome shows: it keeps its settings, docks itself and
// draws its split, dock menu and device toolbar. But those bindings tell no one
// where the page goes, whether DevTools are docked, or to close. This wraps those
// few calls on the frontend's host and sends them to tandem over the local bridge,
// on the `embedder` path, where tandem places the page and its own DevTools view.
(() => {
  const address = new URLSearchParams(location.search).get('ws');
  if (!address) {
    return;
  }
  const socket = new WebSocket(`ws://${address}/embedder`);
  const waiting = [];
  socket.onopen = () => {
    for (const message of waiting.splice(0)) {
      socket.send(message);
    }
  };
  const tell = (method, params) => {
    const message = JSON.stringify({method, params});
    if (socket.readyState === WebSocket.OPEN) {
      socket.send(message);
    } else {
      waiting.push(message);
    }
  };

  const hook = (host) => {
    if (!host || host.__tandem) {
      return;
    }
    Object.defineProperty(host, '__tandem', {value: true});
    const setBounds = host.setInspectedPageBounds?.bind(host);
    host.setInspectedPageBounds = (bounds) => {
      tell('setInspectedPageBounds', [bounds]);
      setBounds?.(bounds);
    };
    const setDocked = host.setIsDocked?.bind(host);
    host.setIsDocked = (docked, callback) => {
      tell('setIsDocked', [docked]);
      if (setDocked) {
        setDocked(docked, callback);
      } else {
        callback?.();
      }
    };
    // tandem's, not Chrome's: Chrome would close or open windows of its own.
    host.closeWindow = () => tell('closeWindow', []);
    host.bringToFront = () => tell('bringToFront', []);
    host.openInNewTab = (url) => tell('openInNewTab', [url]);
  };

  // Chromium's compatibility script sets the host as the page starts. Hook it
  // whether it is set already or comes later.
  if (window.InspectorFrontendHost) {
    hook(window.InspectorFrontendHost);
    return;
  }
  let host;
  Object.defineProperty(window, 'InspectorFrontendHost', {
    configurable: true,
    enumerable: true,
    get: () => host,
    set: (value) => {
      host = value;
      hook(value);
    },
  });
})();
