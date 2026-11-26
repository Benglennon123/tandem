// Routes WebAuthn `publicKey` requests to the browser process, which runs them through
// the macOS passkey sheet. Runs once per frame, before page scripts. See ADR 0011.
(() => {
  const native = globalThis.__tandemPasskeys;
  delete globalThis.__tandemPasskeys;
  if (typeof native !== "function") return;
  // Blink adds secure context APIs such as `CredentialsContainer` just after the
  // context is created. Patch when they exist: on the first DOM mutation, whose
  // microtask runs before the first parser-inserted script, or on the first timer.
  let patched = false;
  const patch = () => {
    if (patched || !globalThis.isSecureContext || !globalThis.CredentialsContainer) return;
    patched = true;
    install(globalThis.CredentialsContainer);
  };
  if (globalThis.CredentialsContainer) return patch();
  const observer = new MutationObserver(() => {
    observer.disconnect();
    patch();
  });
  if (globalThis.document) {
    observer.observe(document, { childList: true, subtree: true });
  }
  setTimeout(() => {
    observer.disconnect();
    patch();
  }, 0);

  function install(Container) {
  const originalCreate = Container.prototype.create;
  const originalGet = Container.prototype.get;

  const bytes = (src) =>
    src instanceof ArrayBuffer
      ? new Uint8Array(src)
      : new Uint8Array(src.buffer, src.byteOffset, src.byteLength);
  const b64 = (src) => {
    let text = "";
    for (const b of bytes(src)) text += String.fromCharCode(b);
    return btoa(text).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  };
  const buffer = (value) => {
    if (value == null) return null;
    const text = atob(value.replace(/-/g, "+").replace(/_/g, "/"));
    const out = new Uint8Array(text.length);
    for (let i = 0; i < text.length; i++) out[i] = text.charCodeAt(i);
    return out.buffer;
  };
  const descriptors = (list) =>
    Array.from(list || [], (d) => ({ type: d.type, id: b64(d.id), transports: d.transports }));

  const createJson = (o) => ({
    rp: o.rp,
    user: { id: b64(o.user.id), name: o.user.name, displayName: o.user.displayName },
    challenge: b64(o.challenge),
    pubKeyCredParams: o.pubKeyCredParams || [],
    timeout: o.timeout,
    excludeCredentials: descriptors(o.excludeCredentials),
    authenticatorSelection: o.authenticatorSelection,
    attestation: o.attestation,
    extensions: { credProps: !!(o.extensions && o.extensions.credProps) },
  });
  const getJson = (o) => ({
    challenge: b64(o.challenge),
    rpId: o.rpId,
    allowCredentials: descriptors(o.allowCredentials),
    userVerification: o.userVerification,
    timeout: o.timeout,
  });

  const proto = (C) => (typeof C === "function" ? C.prototype : Object.prototype);
  const define = (target, values) => {
    for (const [key, value] of Object.entries(values)) {
      Object.defineProperty(target, key, {
        value,
        enumerable: typeof value !== "function",
        configurable: true,
      });
    }
    return target;
  };
  const copy = (value) => JSON.parse(JSON.stringify(value));
  const credential = (json, created) => {
    const r = json.response;
    const response = created
      ? define(Object.create(proto(globalThis.AuthenticatorAttestationResponse)), {
          clientDataJSON: buffer(r.clientDataJSON),
          attestationObject: buffer(r.attestationObject),
          getTransports: () => r.transports.slice(),
          getAuthenticatorData: () => buffer(r.authenticatorData),
          getPublicKey: () => buffer(r.publicKey),
          getPublicKeyAlgorithm: () => r.publicKeyAlgorithm,
        })
      : define(Object.create(proto(globalThis.AuthenticatorAssertionResponse)), {
          clientDataJSON: buffer(r.clientDataJSON),
          authenticatorData: buffer(r.authenticatorData),
          signature: buffer(r.signature),
          userHandle: buffer(r.userHandle),
        });
    return define(Object.create(proto(globalThis.PublicKeyCredential)), {
      id: json.id,
      rawId: buffer(json.rawId),
      type: json.type,
      authenticatorAttachment: json.authenticatorAttachment,
      response,
      getClientExtensionResults: () => copy(json.clientExtensionResults),
      toJSON: () => copy(json),
    });
  };

  const aborted = (signal) =>
    signal.reason ?? new DOMException("The request was aborted.", "AbortError");
  const run = (kind, json, signal) =>
    new Promise((resolve, reject) => {
      if (signal && signal.aborted) return reject(aborted(signal));
      let done = false;
      const id = native(kind, JSON.stringify(json), (ok, payload) => {
        if (done) return;
        done = true;
        if (ok) return resolve(credential(JSON.parse(payload), kind === "create"));
        const e = JSON.parse(payload);
        reject(e.name === "TypeError" ? new TypeError(e.message) : new DOMException(e.message, e.name));
      });
      if (signal) {
        signal.addEventListener(
          "abort",
          () => {
            if (done) return;
            done = true;
            native("cancel", id);
            reject(aborted(signal));
          },
          { once: true },
        );
      }
    });

  const wrap = (original, kind) =>
    function (options) {
      if (!options || !options.publicKey) return original.call(this, options);
      if (kind === "get" && options.mediation === "conditional") {
        return Promise.reject(
          new DOMException("Passkey autofill is not supported yet.", "NotSupportedError"),
        );
      }
      let json;
      try {
        json = kind === "create" ? createJson(options.publicKey) : getJson(options.publicKey);
      } catch (_) {
        return Promise.reject(new TypeError("Invalid publicKey options."));
      }
      return run(kind, json, options.signal);
    };
  for (const [name, original] of [["create", originalCreate], ["get", originalGet]]) {
    Object.defineProperty(Container.prototype, name, {
      value: wrap(original, name),
      writable: true,
      configurable: true,
    });
  }

  const Pkc = globalThis.PublicKeyCredential;
  if (typeof Pkc === "function") {
    Pkc.isUserVerifyingPlatformAuthenticatorAvailable = () => Promise.resolve(true);
    Pkc.isConditionalMediationAvailable = () => Promise.resolve(false);
  }
  }
})();
