// Tells tandem when the page starts a WebAuthn request, so it can ask macOS for
// Bluetooth before Chromium looks for a phone or a security key nearby. It only
// watches. The page's request runs unchanged. Runs once per frame, before page
// scripts. See crates/tandem-engine-cef/src/nearby_sign_in.
(() => {
  const native = globalThis.__tandemNearbySignIn;
  delete globalThis.__tandemNearbySignIn;
  if (typeof native !== "function") return;
  // Blink adds `CredentialsContainer` just after the context is created. Patch on
  // the first DOM mutation, before the first parser-inserted script, or the first
  // timer, as the passkey shim does.
  let patched = false;
  const patch = () => {
    if (patched || !globalThis.isSecureContext || !globalThis.CredentialsContainer) return;
    patched = true;
    watch(globalThis.CredentialsContainer.prototype);
  };
  if (globalThis.CredentialsContainer) return patch();
  const observer = new MutationObserver(() => {
    observer.disconnect();
    patch();
  });
  if (globalThis.document) observer.observe(document, { childList: true, subtree: true });
  setTimeout(() => {
    observer.disconnect();
    patch();
  }, 0);

  // Only what decides whether a phone or a key may be used. Never ids or challenges.
  const summary = (kind, options) => {
    const p = options.publicKey;
    const list = kind === "create" ? p.excludeCredentials : p.allowCredentials;
    return {
      kind,
      mediation: options.mediation || null,
      attachment: (p.authenticatorSelection && p.authenticatorSelection.authenticatorAttachment) || null,
      hints: Array.from(p.hints || [], String),
      transports: Array.from(list || [], (d) => Array.from((d && d.transports) || [], String)),
    };
  };

  function watch(proto) {
    for (const kind of ["create", "get"]) {
      const original = proto[kind];
      if (typeof original !== "function") continue;
      Object.defineProperty(proto, kind, {
        value: function (options) {
          try {
            if (options && options.publicKey) native(JSON.stringify(summary(kind, options)));
          } catch (_) {}
          return original.call(this, options);
        },
        writable: true,
        configurable: true,
      });
    }
  }
})();
