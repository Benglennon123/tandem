// `URL` and `URLSearchParams`, as the URL Standard defines them. Runs after the prelude.
//
// It takes the `__url` native off the global object. Parsing, setters and query
// encoding go through it, to the `url` crate in `url.rs`.
'use strict';
(() => {
  const native = globalThis.__url;
  delete globalThis.__url;
  const call = (op, ...args) => {
    const reply = JSON.parse(native(op, JSON.stringify(args)));
    if ('error' in reply) throw new TypeError(reply.error);
    return reply.ok;
  };

  const PARTS = ['origin', 'protocol', 'username', 'password', 'host', 'hostname', 'port', 'pathname', 'search', 'hash'];
  const SETTABLE = new Set(PARTS.filter((p) => p !== 'origin'));
  const state = new WeakMap();

  class URLSearchParams {
    constructor(init = '') {
      let list = [];
      if (init instanceof URLSearchParams) list = state.get(init).list.map((p) => [...p]);
      else if (typeof init === 'object' && init !== null && typeof init[Symbol.iterator] === 'function') {
        for (const pair of init) {
          const items = [...pair];
          if (items.length !== 2) throw new TypeError('URLSearchParams: each pair needs a name and a value');
          list.push([String(items[0]), String(items[1])]);
        }
      } else if (typeof init === 'object' && init !== null) {
        list = Object.keys(init).map((k) => [k, String(init[k])]);
      } else list = call('query', String(init));
      state.set(this, { list, url: null });
    }
    get size() { return state.get(this).list.length; }
    append(name, value) { this.#list().push([String(name), String(value)]); this.#update(); }
    delete(name, value) {
      const s = state.get(this);
      s.list = s.list.filter(([k, v]) => k !== String(name) || (value !== undefined && v !== String(value)));
      this.#update();
    }
    get(name) { return this.#list().find(([k]) => k === String(name))?.[1] ?? null; }
    getAll(name) { return this.#list().filter(([k]) => k === String(name)).map(([, v]) => v); }
    has(name, value) {
      return this.#list().some(([k, v]) => k === String(name) && (value === undefined || v === String(value)));
    }
    set(name, value) {
      const s = state.get(this);
      const at = s.list.findIndex(([k]) => k === String(name));
      if (at < 0) s.list.push([String(name), String(value)]);
      else {
        s.list[at][1] = String(value);
        s.list = s.list.filter(([k], i) => i <= at || k !== String(name));
      }
      this.#update();
    }
    sort() {
      // Stable, by UTF-16 code units, as the standard says.
      const s = state.get(this);
      s.list = s.list.map((p, i) => [p, i]).sort((a, b) => (a[0][0] < b[0][0] ? -1 : a[0][0] > b[0][0] ? 1 : a[1] - b[1])).map(([p]) => p);
      this.#update();
    }
    forEach(fn, self) { for (const [k, v] of this.#list()) fn.call(self, v, k, this); }
    *keys() { for (const [k] of this.#list()) yield k; }
    *values() { for (const [, v] of this.#list()) yield v; }
    *entries() { for (const [k, v] of this.#list()) yield [k, v]; }
    [Symbol.iterator]() { return this.entries(); }
    toString() { return call('encode', this.#list()); }
    #list() { return state.get(this).list; }
    #update() {
      const url = state.get(this).url;
      if (!url) return;
      const query = this.toString();
      const s = state.get(url);
      // An empty query drops the `?`, as the standard says.
      s.parts = call('set', s.parts.href, 'search', query);
    }
  }

  class URL {
    constructor(input, base) {
      const parts = call('parse', String(input), base === undefined ? null : String(base));
      const params = new URLSearchParams(parts.search);
      state.set(this, { parts, params });
      state.get(params).url = this;
    }
    static canParse(input, base) {
      try { new URL(input, base); return true; } catch { return false; }
    }
    static parse(input, base) {
      try { return new URL(input, base); } catch { return null; }
    }
    get href() { return state.get(this).parts.href; }
    set href(value) {
      const s = state.get(this);
      s.parts = call('parse', String(value), null);
      state.get(s.params).list = call('query', s.parts.search);
    }
    get searchParams() { return state.get(this).params; }
    toString() { return this.href; }
    toJSON() { return this.href; }
  }
  for (const part of PARTS) {
    const descriptor = { get() { return state.get(this).parts[part]; }, configurable: true };
    if (SETTABLE.has(part)) {
      descriptor.set = function (value) {
        const s = state.get(this);
        s.parts = call('set', s.parts.href, part, String(value));
        if (part === 'search') state.get(s.params).list = call('query', s.parts.search);
      };
    }
    Object.defineProperty(URL.prototype, part, descriptor);
  }

  for (const [name, value] of [['URL', URL], ['URLSearchParams', URLSearchParams]]) {
    Object.defineProperty(globalThis, name, { value, writable: true, configurable: true });
  }
})();
