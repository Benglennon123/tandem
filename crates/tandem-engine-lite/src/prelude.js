// The light engine's window. Runs once per page, before page scripts.
//
// Builds the DOM API on the `__tandem` natives in js.rs. Nodes are integer IDs in the
// Rust arena; wrappers here are cached per ID so identity holds. Anything that needs
// layout, network from script, navigation or a dialog calls `unsupported`, which makes
// the load escalate to CEF.
(function (global) {
  'use strict';
  const n = global.__tandem;
  delete global.__tandem;

  const ID = Symbol('id');
  const unsupported = (what) => n.unsupported(what);
  const startTime = Date.now();
  let clock = 0;
  const perfNow = () => clock + (Date.now() - startTime);

  // Errors.

  class DOMException extends Error {
    constructor(message = '', name = 'Error') {
      super(message);
      this.name = name;
    }
  }

  function report(e) {
    if (e instanceof TypeError || e instanceof ReferenceError) {
      n.unsupported('script error: ' + e.message);
    }
    n.log(2, 'uncaught: ' + String(e && e.stack ? e.stack : e));
  }

  function guard(fn) {
    return function () {
      try {
        return fn.apply(this, arguments);
      } catch (e) {
        // A native DOM error comes back as "Name: message" with a name set.
        if (e && e.name && e.name !== 'Error' && !(e instanceof DOMException) && !(e instanceof TypeError)) {
          throw new DOMException(String(e.message).replace(/^\w+: /, ''), e.name);
        }
        throw e;
      }
    };
  }

  // Events.

  const LISTENERS = new WeakMap();
  const STOP = Symbol('stop');
  const STOP_NOW = Symbol('stopNow');

  class Event {
    constructor(type, init = {}) {
      this.type = String(type);
      this.bubbles = !!init.bubbles;
      this.cancelable = !!init.cancelable;
      this.composed = !!init.composed;
      this.defaultPrevented = false;
      this.target = null;
      this.currentTarget = null;
      this.eventPhase = 0;
      this.isTrusted = false;
      this.timeStamp = perfNow();
      this[STOP] = false;
      this[STOP_NOW] = false;
    }
    preventDefault() {
      if (this.cancelable) this.defaultPrevented = true;
    }
    stopPropagation() {
      this[STOP] = true;
    }
    stopImmediatePropagation() {
      this[STOP] = true;
      this[STOP_NOW] = true;
    }
    initEvent(type, bubbles, cancelable) {
      this.type = String(type);
      this.bubbles = !!bubbles;
      this.cancelable = !!cancelable;
    }
    composedPath() {
      return this.target ? eventPath(this.target) : [];
    }
  }
  Event.NONE = 0;
  Event.CAPTURING_PHASE = 1;
  Event.AT_TARGET = 2;
  Event.BUBBLING_PHASE = 3;

  class CustomEvent extends Event {
    constructor(type, init = {}) {
      super(type, init);
      this.detail = init.detail === undefined ? null : init.detail;
    }
  }
  class UIEvent extends Event {}
  class MouseEvent extends UIEvent {}
  class PointerEvent extends MouseEvent {}
  class KeyboardEvent extends UIEvent {}
  class FocusEvent extends UIEvent {}
  class InputEvent extends UIEvent {}
  class ErrorEvent extends Event {}
  class PopStateEvent extends Event {}
  class ProgressEvent extends Event {}

  function eventPath(target) {
    const path = [];
    for (let t = target; t; t = t instanceof Node ? t.parentNode : null) path.push(t);
    if (path[path.length - 1] === document) path.push(global);
    return path;
  }

  function invoke(target, entry, ev) {
    const cb = entry.cb;
    try {
      if (typeof cb === 'function') cb.call(target, ev);
      else if (cb && typeof cb.handleEvent === 'function') cb.handleEvent(ev);
    } catch (e) {
      report(e);
    }
  }

  function fire(target, ev, capture) {
    const map = LISTENERS.get(target);
    const list = map && map.get(ev.type);
    if (list) {
      for (const entry of list.slice()) {
        if (ev[STOP_NOW]) break;
        if (entry.capture !== capture && ev.eventPhase !== Event.AT_TARGET) continue;
        if (entry.once) removeListener(target, ev.type, entry.cb, entry.capture);
        ev.currentTarget = target;
        invoke(target, entry, ev);
      }
    }
    // `onclick = fn` style handlers, at target and while bubbling.
    if (!capture) {
      const handler = target['on' + ev.type];
      if (typeof handler === 'function') invoke(target, { cb: handler }, ev);
    }
  }

  function removeListener(target, type, cb, capture) {
    const map = LISTENERS.get(target);
    const list = map && map.get(type);
    if (!list) return;
    const i = list.findIndex((e) => e.cb === cb && e.capture === capture);
    if (i >= 0) list.splice(i, 1);
  }

  const eventTargetMethods = {
    addEventListener(type, cb, opts) {
      if (!cb) return;
      const capture = typeof opts === 'boolean' ? opts : !!(opts && opts.capture);
      let map = LISTENERS.get(this);
      if (!map) LISTENERS.set(this, (map = new Map()));
      let list = map.get(type);
      if (!list) map.set(type, (list = []));
      if (list.some((e) => e.cb === cb && e.capture === capture)) return;
      list.push({ cb, capture, once: !!(opts && opts.once) });
    },
    removeEventListener(type, cb, opts) {
      const capture = typeof opts === 'boolean' ? opts : !!(opts && opts.capture);
      removeListener(this, type, cb, capture);
    },
    dispatchEvent(ev) {
      if (!(ev instanceof Event)) throw new TypeError("parameter 1 is not of type 'Event'");
      ev.target = this;
      const path = eventPath(this);
      ev[STOP] = false;
      ev[STOP_NOW] = false;
      ev.eventPhase = Event.CAPTURING_PHASE;
      for (let i = path.length - 1; i > 0 && !ev[STOP]; i--) fire(path[i], ev, true);
      ev.eventPhase = Event.AT_TARGET;
      if (!ev[STOP]) fire(this, ev, false);
      ev.eventPhase = Event.BUBBLING_PHASE;
      if (ev.bubbles) for (let i = 1; i < path.length && !ev[STOP]; i++) fire(path[i], ev, false);
      ev.eventPhase = Event.NONE;
      ev.currentTarget = null;
      return !ev.defaultPrevented;
    },
  };

  class EventTarget {}
  Object.assign(EventTarget.prototype, eventTargetMethods);

  // Nodes.

  const wrappers = new Map();

  function wrap(id) {
    if (id === null || id === undefined || id < 0) return null;
    let w = wrappers.get(id);
    if (w) return w;
    let C;
    switch (n.node_type(id)) {
      case 1:
        C = elementClass(n.tag(id));
        break;
      case 3:
        C = Text;
        break;
      case 8:
        C = Comment;
        break;
      case 11:
        C = DocumentFragment;
        break;
      default:
        return null;
    }
    w = Object.create(C.prototype);
    w[ID] = id;
    wrappers.set(id, w);
    return w;
  }

  function adopt(obj, id) {
    obj[ID] = id;
    wrappers.set(id, obj);
    return obj;
  }

  function idOf(node, what = 'Node') {
    if (!(node instanceof Node)) throw new TypeError(`parameter is not of type '${what}'`);
    return node[ID];
  }

  function list(items) {
    items.item = (i) => items[i] ?? null;
    return items;
  }

  function toNode(x) {
    return x instanceof Node ? x : document.createTextNode(String(x));
  }

  function fragmentOf(nodes) {
    if (nodes.length === 1) return toNode(nodes[0]);
    const f = document.createDocumentFragment();
    for (const x of nodes) f.appendChild(toNode(x));
    return f;
  }

  const insert = guard((parent, child, before) => n.insert(parent, child, before));

  class Node extends EventTarget {
    get nodeType() {
      return n.node_type(this[ID]);
    }
    get nodeName() {
      switch (this.nodeType) {
        case 1:
          return this.tagName;
        case 3:
          return '#text';
        case 8:
          return '#comment';
        case 9:
          return '#document';
        default:
          return '#document-fragment';
      }
    }
    get parentNode() {
      const p = n.parent(this[ID]);
      return p === 0 ? document : wrap(p);
    }
    get parentElement() {
      const p = this.parentNode;
      return p && p.nodeType === 1 ? p : null;
    }
    get childNodes() {
      return list(n.children(this[ID]).map(wrap));
    }
    get firstChild() {
      const c = n.children(this[ID]);
      return c.length ? wrap(c[0]) : null;
    }
    get lastChild() {
      const c = n.children(this[ID]);
      return c.length ? wrap(c[c.length - 1]) : null;
    }
    get nextSibling() {
      return sibling(this, 1, false);
    }
    get previousSibling() {
      return sibling(this, -1, false);
    }
    get ownerDocument() {
      return this === document ? null : document;
    }
    get isConnected() {
      return n.contains(0, this[ID]);
    }
    get textContent() {
      return this === document ? null : n.text(this[ID]);
    }
    set textContent(v) {
      n.set_text(this[ID], v == null ? '' : String(v));
    }
    get nodeValue() {
      return this.nodeType === 3 || this.nodeType === 8 ? n.text(this[ID]) : null;
    }
    set nodeValue(v) {
      if (this.nodeType === 3 || this.nodeType === 8) n.set_text(this[ID], String(v ?? ''));
    }
    get baseURI() {
      return n.base_url();
    }
    appendChild(child) {
      insert(this[ID], idOf(child), -1);
      return child;
    }
    insertBefore(child, ref) {
      insert(this[ID], idOf(child), ref ? idOf(ref) : -1);
      return child;
    }
    removeChild(child) {
      if (n.parent(idOf(child)) !== this[ID]) {
        throw new DOMException('the node is not a child of this node', 'NotFoundError');
      }
      n.remove(child[ID]);
      return child;
    }
    replaceChild(next, old) {
      if (next === old) return old;
      this.insertBefore(next, old);
      return this.removeChild(old);
    }
    contains(other) {
      return !!other && other instanceof Node && n.contains(this[ID], other[ID]);
    }
    cloneNode(deep = false) {
      return wrap(n.clone(this[ID], !!deep));
    }
    hasChildNodes() {
      return n.children(this[ID]).length > 0;
    }
    getRootNode() {
      let x = this;
      while (x.parentNode) x = x.parentNode;
      return x;
    }
    isSameNode(other) {
      return this === other;
    }
    isEqualNode(other) {
      return !!other && other instanceof Node && n.outer_html(this[ID]) === n.outer_html(other[ID]);
    }
    normalize() {}
  }
  const NODE_TYPES = {
    ELEMENT_NODE: 1,
    ATTRIBUTE_NODE: 2,
    TEXT_NODE: 3,
    CDATA_SECTION_NODE: 4,
    PROCESSING_INSTRUCTION_NODE: 7,
    COMMENT_NODE: 8,
    DOCUMENT_NODE: 9,
    DOCUMENT_TYPE_NODE: 10,
    DOCUMENT_FRAGMENT_NODE: 11,
  };
  Object.assign(Node, NODE_TYPES);
  Object.assign(Node.prototype, NODE_TYPES);

  function sibling(node, step, elementsOnly) {
    const p = n.parent(node[ID]);
    if (p < 0) return null;
    const kids = n.children(p);
    for (let i = kids.indexOf(node[ID]) + step; i >= 0 && i < kids.length; i += step) {
      if (!elementsOnly || n.node_type(kids[i]) === 1) return wrap(kids[i]);
    }
    return null;
  }

  // Selectors: type, universal, #id, .class, attribute operators, the four combinators,
  // and a few structural pseudo-classes. Anything else asks for escalation.

  const selectorCache = new Map();

  function parseSelector(text) {
    const cached = selectorCache.get(text);
    if (cached) return cached;
    let i = 0;
    const s = String(text).trim();
    const fail = () => {
      throw new DOMException(`'${s}' is not a valid selector`, 'SyntaxError');
    };
    const ws = () => {
      while (i < s.length && /\s/.test(s[i])) i++;
    };
    const ident = () => {
      let out = '';
      while (i < s.length) {
        const c = s[i];
        if (c === '\\' && i + 1 < s.length) {
          out += s[i + 1];
          i += 2;
        } else if (/[\w\- -￿]/.test(c)) {
          out += c;
          i++;
        } else break;
      }
      return out;
    };
    const compound = () => {
      const c = { tag: null, ids: [], classes: [], attrs: [], pseudos: [] };
      let any = false;
      if (s[i] === '*') {
        i++;
        any = true;
      } else if (/[\w\-\\ -￿]/.test(s[i] || '')) {
        c.tag = ident().toLowerCase();
        any = true;
      }
      for (;;) {
        const ch = s[i];
        if (ch === '#') {
          i++;
          c.ids.push(ident());
        } else if (ch === '.') {
          i++;
          c.classes.push(ident());
        } else if (ch === '[') {
          i++;
          ws();
          const name = ident().toLowerCase();
          ws();
          let op = null;
          let value = null;
          let insensitive = false;
          const m = /^([~|^$*]?=)/.exec(s.slice(i));
          if (m) {
            op = m[1];
            i += op.length;
            ws();
            const q = s[i];
            if (q === '"' || q === "'") {
              const end = s.indexOf(q, i + 1);
              if (end < 0) fail();
              value = s.slice(i + 1, end);
              i = end + 1;
            } else value = ident();
            ws();
            if (/[iI]/.test(s[i] || '') && /[\s\]]/.test(s[i + 1] || '')) {
              insensitive = true;
              i++;
              ws();
            }
          }
          if (s[i] !== ']' || !name) fail();
          i++;
          c.attrs.push({ name, op, value, insensitive });
        } else if (ch === ':') {
          i++;
          if (s[i] === ':') unsupported('selector pseudo-element');
          const name = ident().toLowerCase();
          let arg = null;
          if (s[i] === '(') {
            let depth = 1;
            const start = ++i;
            while (i < s.length && depth) {
              if (s[i] === '(') depth++;
              else if (s[i] === ')') depth--;
              i++;
            }
            if (depth) fail();
            arg = s.slice(start, i - 1).trim();
          }
          c.pseudos.push(pseudo(name, arg));
        } else break;
        any = true;
      }
      if (!any) fail();
      return c;
    };
    const groups = [];
    for (;;) {
      ws();
      const parts = [{ comb: null, c: compound() }];
      for (;;) {
        const before = i;
        ws();
        if (i >= s.length || s[i] === ',') break;
        let comb = ' ';
        if ('>+~'.includes(s[i])) {
          comb = s[i++];
          ws();
        } else if (i === before) fail();
        parts.push({ comb, c: compound() });
      }
      groups.push(parts);
      if (s[i] === ',') {
        i++;
        continue;
      }
      if (i < s.length) fail();
      break;
    }
    selectorCache.set(text, groups);
    return groups;
  }

  function nth(arg) {
    const a = arg.replace(/\s+/g, '').toLowerCase();
    if (a === 'odd') return [2, 1];
    if (a === 'even') return [2, 0];
    const m = /^([+-]?\d*)n([+-]\d+)?$/.exec(a);
    if (m) {
      const k = m[1] === '' || m[1] === '+' ? 1 : m[1] === '-' ? -1 : parseInt(m[1], 10);
      return [k, m[2] ? parseInt(m[2], 10) : 0];
    }
    if (/^[+-]?\d+$/.test(a)) return [0, parseInt(a, 10)];
    throw new DOMException(`bad :nth argument '${arg}'`, 'SyntaxError');
  }

  function nthMatches([a, b], pos) {
    if (a === 0) return pos === b;
    return (pos - b) / a >= 0 && (pos - b) % a === 0;
  }

  function pseudo(name, arg) {
    const index = (el) => {
      const p = el.parentNode;
      const kids = p ? p.children : [el];
      return [kids.indexOf(el), kids.length];
    };
    switch (name) {
      case 'first-child':
        return (el) => index(el)[0] === 0;
      case 'last-child':
        return (el) => {
          const [i, len] = index(el);
          return i === len - 1;
        };
      case 'only-child':
        return (el) => index(el)[1] === 1;
      case 'nth-child': {
        const f = nth(arg || '');
        return (el) => nthMatches(f, index(el)[0] + 1);
      }
      case 'nth-last-child': {
        const f = nth(arg || '');
        return (el) => {
          const [i, len] = index(el);
          return nthMatches(f, len - i);
        };
      }
      case 'not': {
        const inner = parseSelector(arg || '');
        return (el) => !matchesGroups(el, inner, null);
      }
      case 'is':
      case 'where': {
        const inner = parseSelector(arg || '');
        return (el) => matchesGroups(el, inner, null);
      }
      case 'root':
        return (el) => el === document.documentElement;
      case 'empty':
        return (el) => n.children(el[ID]).every((c) => n.node_type(c) === 8);
      case 'checked':
        return (el) => el.hasAttribute('checked') || el.hasAttribute('selected');
      case 'disabled':
        return (el) => el.hasAttribute('disabled');
      case 'enabled':
        return (el) => !el.hasAttribute('disabled');
      case 'scope':
        return (el, scope) => el === (scope || document.documentElement);
      default:
        unsupported('selector :' + name);
    }
  }

  function matchesCompound(el, c, scope) {
    if (c.tag && el.localName.toLowerCase() !== c.tag) return false;
    for (const id of c.ids) if (n.get_attr(el[ID], 'id') !== id) return false;
    if (c.classes.length) {
      const have = (n.get_attr(el[ID], 'class') || '').split(/\s+/);
      for (const k of c.classes) if (!have.includes(k)) return false;
    }
    for (const a of c.attrs) {
      let v = n.get_attr(el[ID], a.name);
      if (v === null) return false;
      if (!a.op) continue;
      let want = a.value;
      if (a.insensitive) {
        v = v.toLowerCase();
        want = want.toLowerCase();
      }
      const ok =
        a.op === '='
          ? v === want
          : a.op === '~='
            ? v.split(/\s+/).includes(want)
            : a.op === '|='
              ? v === want || v.startsWith(want + '-')
              : a.op === '^='
                ? want !== '' && v.startsWith(want)
                : a.op === '$='
                  ? want !== '' && v.endsWith(want)
                  : want !== '' && v.includes(want);
      if (!ok) return false;
    }
    for (const p of c.pseudos) if (!p(el, scope)) return false;
    return true;
  }

  function matchesParts(el, parts, k, scope) {
    if (!matchesCompound(el, parts[k].c, scope)) return false;
    if (k === 0) return true;
    const comb = parts[k].comb;
    if (comb === '>') {
      const p = el.parentElement;
      return !!p && matchesParts(p, parts, k - 1, scope);
    }
    if (comb === ' ') {
      for (let p = el.parentElement; p; p = p.parentElement) {
        if (matchesParts(p, parts, k - 1, scope)) return true;
      }
      return false;
    }
    if (comb === '+') {
      const p = el.previousElementSibling;
      return !!p && matchesParts(p, parts, k - 1, scope);
    }
    for (let p = el.previousElementSibling; p; p = p.previousElementSibling) {
      if (matchesParts(p, parts, k - 1, scope)) return true;
    }
    return false;
  }

  function matchesGroups(el, groups, scope) {
    return groups.some((parts) => matchesParts(el, parts, parts.length - 1, scope));
  }

  function select(root, sel, one) {
    const groups = parseSelector(sel);
    const scope = root instanceof Element ? root : null;
    const out = [];
    for (const id of n.elements(root[ID])) {
      const el = wrap(id);
      if (matchesGroups(el, groups, scope)) {
        if (one) return el;
        out.push(el);
      }
    }
    return one ? null : list(out);
  }

  // Mixins shared by elements, the document and fragments.

  const parentNodeMethods = {
    get children() {
      return list(n.children(this[ID]).filter((c) => n.node_type(c) === 1).map(wrap));
    },
    get childElementCount() {
      return this.children.length;
    },
    get firstElementChild() {
      return this.children[0] || null;
    },
    get lastElementChild() {
      const c = this.children;
      return c[c.length - 1] || null;
    },
    append(...nodes) {
      this.appendChild(fragmentOf(nodes));
    },
    prepend(...nodes) {
      this.insertBefore(fragmentOf(nodes), this.firstChild);
    },
    replaceChildren(...nodes) {
      n.set_text(this[ID], '');
      if (nodes.length) this.append(...nodes);
    },
    querySelector(sel) {
      return select(this, sel, true);
    },
    querySelectorAll(sel) {
      return select(this, sel, false);
    },
    getElementsByTagName(name) {
      const want = String(name).toLowerCase();
      return list(
        n
          .elements(this[ID])
          .filter((id) => want === '*' || n.tag(id).toLowerCase() === want)
          .map(wrap),
      );
    },
    getElementsByClassName(names) {
      const want = String(names).split(/\s+/).filter(Boolean);
      return list(
        n
          .elements(this[ID])
          .filter((id) => {
            const have = (n.get_attr(id, 'class') || '').split(/\s+/);
            return want.length > 0 && want.every((k) => have.includes(k));
          })
          .map(wrap),
      );
    },
  };

  const childNodeMethods = {
    get nextElementSibling() {
      return sibling(this, 1, true);
    },
    get previousElementSibling() {
      return sibling(this, -1, true);
    },
    remove() {
      n.remove(this[ID]);
    },
    before(...nodes) {
      const p = this.parentNode;
      if (p) p.insertBefore(fragmentOf(nodes), this);
    },
    after(...nodes) {
      const p = this.parentNode;
      if (p) p.insertBefore(fragmentOf(nodes), this.nextSibling);
    },
    replaceWith(...nodes) {
      const p = this.parentNode;
      if (!p) return;
      const next = this.nextSibling;
      n.remove(this[ID]);
      p.insertBefore(fragmentOf(nodes), next);
    },
  };

  function mixin(target, source) {
    Object.defineProperties(target.prototype, Object.getOwnPropertyDescriptors(source));
  }

  class CharacterData extends Node {
    get data() {
      return n.text(this[ID]);
    }
    set data(v) {
      n.set_text(this[ID], String(v ?? ''));
    }
    get length() {
      return this.data.length;
    }
    appendData(s) {
      this.data += s;
    }
  }
  mixin(CharacterData, childNodeMethods);

  class Text extends CharacterData {
    constructor(data = '') {
      super();
      adopt(this, n.create(3, String(data)));
    }
    get wholeText() {
      return this.data;
    }
  }
  class Comment extends CharacterData {
    constructor(data = '') {
      super();
      adopt(this, n.create(8, String(data)));
    }
  }
  class DocumentFragment extends Node {
    constructor() {
      super();
      adopt(this, n.create(11, ''));
    }
    getElementById(id) {
      return wrap(n.by_id(this[ID], String(id)));
    }
  }
  mixin(DocumentFragment, parentNodeMethods);

  // Elements.

  function camelToKebab(p) {
    return p.replace(/[A-Z]/g, (c) => '-' + c.toLowerCase());
  }
  function kebabToCamel(p) {
    return p.replace(/-([a-z])/g, (_, c) => c.toUpperCase());
  }

  function parseStyle(text) {
    const map = new Map();
    for (const decl of String(text || '').split(';')) {
      const i = decl.indexOf(':');
      if (i > 0) map.set(decl.slice(0, i).trim().toLowerCase(), decl.slice(i + 1).trim());
    }
    return map;
  }

  const styles = new WeakMap();
  function styleFor(el) {
    let s = styles.get(el);
    if (s) return s;
    const read = () => parseStyle(n.get_attr(el[ID], 'style'));
    const write = (map) => {
      const text = [...map].map(([k, v]) => `${k}: ${v}`).join('; ');
      if (text) n.set_attr(el[ID], 'style', text);
      else n.remove_attr(el[ID], 'style');
    };
    const setProp = (k, v) => {
      const map = read();
      const key = k.startsWith('--') ? k : camelToKebab(k).toLowerCase();
      if (v === null || v === undefined || v === '') map.delete(key);
      else map.set(key, String(v));
      write(map);
    };
    const methods = {
      setProperty: (k, v) => setProp(k, v),
      getPropertyValue: (k) => read().get(String(k).toLowerCase()) || '',
      removeProperty: (k) => {
        const old = read().get(String(k).toLowerCase()) || '';
        setProp(String(k), null);
        return old;
      },
      item: (i) => [...read().keys()][i] || '',
    };
    s = new Proxy(
      {},
      {
        get(_, p) {
          if (typeof p === 'symbol') return undefined;
          if (p === 'cssText') return n.get_attr(el[ID], 'style') || '';
          if (p === 'length') return read().size;
          if (p in methods) return methods[p];
          return read().get(p.startsWith('--') ? p : camelToKebab(p)) || '';
        },
        set(_, p, v) {
          if (typeof p === 'symbol') return true;
          if (p === 'cssText') n.set_attr(el[ID], 'style', String(v));
          else setProp(p, v);
          return true;
        },
      },
    );
    styles.set(el, s);
    return s;
  }

  const datasets = new WeakMap();
  function datasetFor(el) {
    let d = datasets.get(el);
    if (d) return d;
    const attr = (p) => 'data-' + camelToKebab(String(p));
    d = new Proxy(
      {},
      {
        get: (_, p) => (typeof p === 'symbol' ? undefined : (n.get_attr(el[ID], attr(p)) ?? undefined)),
        set: (_, p, v) => {
          n.set_attr(el[ID], attr(p), String(v));
          return true;
        },
        has: (_, p) => typeof p === 'string' && n.get_attr(el[ID], attr(p)) !== null,
        deleteProperty: (_, p) => {
          n.remove_attr(el[ID], attr(p));
          return true;
        },
        ownKeys: () =>
          el
            .getAttributeNames()
            .filter((k) => k.startsWith('data-'))
            .map((k) => kebabToCamel(k.slice(5))),
        getOwnPropertyDescriptor: (_, p) => {
          const v = typeof p === 'string' ? n.get_attr(el[ID], attr(p)) : null;
          return v === null ? undefined : { value: v, enumerable: true, configurable: true, writable: true };
        },
      },
    );
    datasets.set(el, d);
    return d;
  }

  class DOMTokenList {
    constructor(el, attr) {
      this.el = el;
      this.attr = attr;
    }
    tokens() {
      return (n.get_attr(this.el[ID], this.attr) || '').split(/\s+/).filter(Boolean);
    }
    write(tokens) {
      n.set_attr(this.el[ID], this.attr, [...new Set(tokens)].join(' '));
    }
    get length() {
      return this.tokens().length;
    }
    get value() {
      return n.get_attr(this.el[ID], this.attr) || '';
    }
    set value(v) {
      n.set_attr(this.el[ID], this.attr, String(v));
    }
    item(i) {
      return this.tokens()[i] ?? null;
    }
    contains(t) {
      return this.tokens().includes(String(t));
    }
    add(...ts) {
      this.write([...this.tokens(), ...ts.map(String)]);
    }
    remove(...ts) {
      const drop = new Set(ts.map(String));
      this.write(this.tokens().filter((t) => !drop.has(t)));
    }
    toggle(t, force) {
      const has = this.contains(t);
      const want = force === undefined ? !has : !!force;
      if (want && !has) this.add(t);
      if (!want && has) this.remove(t);
      return want;
    }
    replace(a, b) {
      if (!this.contains(a)) return false;
      this.write(this.tokens().map((t) => (t === a ? String(b) : t)));
      return true;
    }
    supports() {
      return true;
    }
    forEach(cb, thisArg) {
      this.tokens().forEach(cb, thisArg);
    }
    toString() {
      return this.value;
    }
    [Symbol.iterator]() {
      return this.tokens()[Symbol.iterator]();
    }
  }

  const classLists = new WeakMap();
  const layout = () => unsupported('layout');

  function tmpFragment(context, html) {
    const tmp = n.create(1, context);
    n.set_inner_html(tmp, String(html));
    const f = document.createDocumentFragment();
    for (const c of n.children(tmp)) n.insert(f[ID], c, -1);
    return f;
  }

  class Element extends Node {
    get tagName() {
      const t = n.tag(this[ID]);
      return t === t.toLowerCase() ? t.toUpperCase() : t;
    }
    get localName() {
      return n.tag(this[ID]);
    }
    get namespaceURI() {
      return 'http://www.w3.org/1999/xhtml';
    }
    get id() {
      return n.get_attr(this[ID], 'id') || '';
    }
    set id(v) {
      n.set_attr(this[ID], 'id', String(v));
    }
    get className() {
      return n.get_attr(this[ID], 'class') || '';
    }
    set className(v) {
      n.set_attr(this[ID], 'class', String(v));
    }
    get classList() {
      let l = classLists.get(this);
      if (!l) classLists.set(this, (l = new DOMTokenList(this, 'class')));
      return l;
    }
    get attributes() {
      const flat = n.attrs(this[ID]);
      const out = [];
      for (let i = 0; i < flat.length; i += 2) out.push({ name: flat[i], value: flat[i + 1], localName: flat[i] });
      out.getNamedItem = (k) => out.find((a) => a.name === k) || null;
      return list(out);
    }
    getAttributeNames() {
      return n.attrs(this[ID]).filter((_, i) => i % 2 === 0);
    }
    hasAttributes() {
      return n.attrs(this[ID]).length > 0;
    }
    getAttribute(k) {
      return n.get_attr(this[ID], String(k).toLowerCase());
    }
    getAttributeNS(_, k) {
      return n.get_attr(this[ID], String(k));
    }
    setAttribute(k, v) {
      guard(() => n.set_attr(this[ID], String(k).toLowerCase(), String(v)))();
    }
    setAttributeNS(_, k, v) {
      guard(() => n.set_attr(this[ID], String(k), String(v)))();
    }
    hasAttribute(k) {
      return n.get_attr(this[ID], String(k).toLowerCase()) !== null;
    }
    removeAttribute(k) {
      n.remove_attr(this[ID], String(k).toLowerCase());
    }
    removeAttributeNS(_, k) {
      n.remove_attr(this[ID], String(k));
    }
    toggleAttribute(k, force) {
      const has = this.hasAttribute(k);
      const want = force === undefined ? !has : !!force;
      if (want && !has) this.setAttribute(k, '');
      if (!want && has) this.removeAttribute(k);
      return want;
    }
    get innerHTML() {
      return n.inner_html(this[ID]);
    }
    set innerHTML(v) {
      n.set_inner_html(this[ID], v == null ? '' : String(v));
    }
    get outerHTML() {
      return n.outer_html(this[ID]);
    }
    set outerHTML(v) {
      const p = this.parentNode;
      if (!p) return;
      p.replaceChild(tmpFragment(p.localName || 'div', v), this);
    }
    get innerText() {
      return this.textContent;
    }
    set innerText(v) {
      this.textContent = v;
    }
    get outerText() {
      return this.textContent;
    }
    insertAdjacentHTML(pos, html) {
      const context = /^(beforebegin|afterend)$/i.test(pos) ? (this.parentNode && this.parentNode.localName) || 'div' : this.localName;
      this.insertAdjacentElement(pos, tmpFragment(context, html));
    }
    insertAdjacentText(pos, text) {
      this.insertAdjacentElement(pos, document.createTextNode(String(text)));
    }
    insertAdjacentElement(pos, node) {
      switch (String(pos).toLowerCase()) {
        case 'beforebegin':
          if (this.parentNode) this.parentNode.insertBefore(node, this);
          break;
        case 'afterbegin':
          this.insertBefore(node, this.firstChild);
          break;
        case 'beforeend':
          this.appendChild(node);
          break;
        case 'afterend':
          if (this.parentNode) this.parentNode.insertBefore(node, this.nextSibling);
          break;
        default:
          throw new DOMException(`bad position '${pos}'`, 'SyntaxError');
      }
      return node;
    }
    matches(sel) {
      return matchesGroups(this, parseSelector(sel), this);
    }
    webkitMatchesSelector(sel) {
      return this.matches(sel);
    }
    closest(sel) {
      const groups = parseSelector(sel);
      for (let el = this; el; el = el.parentElement) if (matchesGroups(el, groups, this)) return el;
      return null;
    }
    getElementsByTagNameNS(_, name) {
      return this.getElementsByTagName(name);
    }
    get style() {
      return styleFor(this);
    }
    set style(v) {
      n.set_attr(this[ID], 'style', String(v));
    }
    get dataset() {
      return datasetFor(this);
    }
    get shadowRoot() {
      return null;
    }
    attachShadow() {
      unsupported('shadow dom');
    }
    getBoundingClientRect() {
      layout();
    }
    getClientRects() {
      layout();
    }
    get offsetWidth() {
      return layout();
    }
    get offsetHeight() {
      return layout();
    }
    get offsetTop() {
      return layout();
    }
    get offsetLeft() {
      return layout();
    }
    get offsetParent() {
      return layout();
    }
    get clientWidth() {
      return layout();
    }
    get clientHeight() {
      return layout();
    }
    get scrollWidth() {
      return layout();
    }
    get scrollHeight() {
      return layout();
    }
    get scrollTop() {
      return 0;
    }
    set scrollTop(_) {}
    get scrollLeft() {
      return 0;
    }
    set scrollLeft(_) {}
    scrollIntoView() {}
    scrollTo() {}
    scrollBy() {}
    scroll() {}
    animate() {
      unsupported('web animations');
    }
    requestFullscreen() {
      unsupported('fullscreen');
    }
  }
  mixin(Element, parentNodeMethods);
  mixin(Element, childNodeMethods);

  let activeElement = null;

  function reflect(C, props) {
    for (const [prop, attr, kind] of props) {
      Object.defineProperty(C.prototype, prop, {
        configurable: true,
        get() {
          const v = n.get_attr(this[ID], attr);
          if (kind === 'bool') return v !== null;
          if (kind === 'url') return v === null ? '' : resolveUrl(v);
          if (kind === 'int') return v === null ? -1 : parseInt(v, 10) || 0;
          return v ?? '';
        },
        set(v) {
          if (kind === 'bool') {
            if (v) n.set_attr(this[ID], attr, '');
            else n.remove_attr(this[ID], attr);
          } else n.set_attr(this[ID], attr, String(v));
        },
      });
    }
  }

  function resolveUrl(v) {
    const parts = n.parse_url(String(v), n.base_url());
    return parts ? parts[0] : String(v);
  }

  class HTMLElement extends Element {
    focus() {
      activeElement = this;
    }
    blur() {
      if (activeElement === this) activeElement = null;
    }
    click() {
      if (this.hasAttribute('disabled')) return;
      this.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, composed: true }));
    }
  }
  reflect(HTMLElement, [
    ['title', 'title'],
    ['lang', 'lang'],
    ['dir', 'dir'],
    ['hidden', 'hidden', 'bool'],
    ['accessKey', 'accesskey'],
    ['draggable', 'draggable', 'bool'],
    ['tabIndex', 'tabindex', 'int'],
  ]);

  const tagClasses = new Map();
  function defineTag(name, tags, props = [], extra = {}) {
    const C = { [name]: class extends HTMLElement {} }[name];
    reflect(C, props);
    Object.defineProperties(C.prototype, Object.getOwnPropertyDescriptors(extra));
    for (const t of tags) tagClasses.set(t, C);
    global[name] = C;
    return C;
  }

  const formProps = [
    ['name', 'name'],
    ['disabled', 'disabled', 'bool'],
    ['required', 'required', 'bool'],
    ['autofocus', 'autofocus', 'bool'],
  ];
  const valueProp = {
    get value() {
      if (this.localName === 'textarea') return this.textContent;
      if (this.localName === 'select') {
        const o = this.querySelector('option[selected]') || this.querySelector('option');
        return o ? o.value : '';
      }
      return n.get_attr(this[ID], 'value') ?? '';
    },
    set value(v) {
      if (this.localName === 'textarea') this.textContent = v;
      else n.set_attr(this[ID], 'value', String(v));
    },
    get form() {
      return this.closest('form');
    },
    get labels() {
      return list(this.id ? [...document.querySelectorAll('label')].filter((l) => l.htmlFor === this.id) : []);
    },
    checkValidity() {
      return true;
    },
    reportValidity() {
      return true;
    },
    setCustomValidity() {},
    select() {},
    setSelectionRange() {},
  };

  defineTag('HTMLAnchorElement', ['a'], [
    ['href', 'href', 'url'],
    ['target', 'target'],
    ['rel', 'rel'],
    ['download', 'download'],
    ['hreflang', 'hreflang'],
    ['type', 'type'],
  ]);
  defineTag('HTMLAreaElement', ['area'], [['href', 'href', 'url'], ['alt', 'alt']]);
  defineTag('HTMLImageElement', ['img'], [
    ['src', 'src', 'url'],
    ['alt', 'alt'],
    ['srcset', 'srcset'],
    ['sizes', 'sizes'],
    ['loading', 'loading'],
    ['decoding', 'decoding'],
    ['crossOrigin', 'crossorigin'],
  ], {
    get complete() {
      return true;
    },
    get naturalWidth() {
      return 0;
    },
    get naturalHeight() {
      return 0;
    },
    decode() {
      return Promise.resolve();
    },
  });
  defineTag('HTMLScriptElement', ['script'], [
    ['src', 'src', 'url'],
    ['type', 'type'],
    ['async', 'async', 'bool'],
    ['defer', 'defer', 'bool'],
    ['noModule', 'nomodule', 'bool'],
    ['crossOrigin', 'crossorigin'],
    ['integrity', 'integrity'],
    ['charset', 'charset'],
  ], {
    get text() {
      return this.textContent;
    },
    set text(v) {
      this.textContent = v;
    },
  });
  defineTag('HTMLLinkElement', ['link'], [
    ['href', 'href', 'url'],
    ['rel', 'rel'],
    ['as', 'as'],
    ['type', 'type'],
    ['media', 'media'],
    ['crossOrigin', 'crossorigin'],
  ], {
    get relList() {
      return new DOMTokenList(this, 'rel');
    },
  });
  defineTag('HTMLInputElement', ['input'], [
    ...formProps,
    ['type', 'type'],
    ['placeholder', 'placeholder'],
    ['checked', 'checked', 'bool'],
    ['defaultChecked', 'checked', 'bool'],
    ['readOnly', 'readonly', 'bool'],
    ['multiple', 'multiple', 'bool'],
    ['min', 'min'],
    ['max', 'max'],
    ['step', 'step'],
    ['pattern', 'pattern'],
    ['autocomplete', 'autocomplete'],
    ['src', 'src', 'url'],
    ['defaultValue', 'value'],
  ], valueProp);
  defineTag('HTMLTextAreaElement', ['textarea'], [
    ...formProps,
    ['placeholder', 'placeholder'],
    ['readOnly', 'readonly', 'bool'],
    ['rows', 'rows', 'int'],
    ['cols', 'cols', 'int'],
  ], valueProp);
  defineTag('HTMLSelectElement', ['select'], [...formProps, ['multiple', 'multiple', 'bool']], {
    get options() {
      return this.querySelectorAll('option');
    },
    get selectedIndex() {
      const opts = [...this.options];
      const i = opts.findIndex((o) => o.hasAttribute('selected'));
      return i < 0 ? (opts.length ? 0 : -1) : i;
    },
  });
  Object.defineProperties(global.HTMLSelectElement.prototype, Object.getOwnPropertyDescriptors(valueProp));
  defineTag('HTMLOptionElement', ['option'], [
    ['disabled', 'disabled', 'bool'],
    ['selected', 'selected', 'bool'],
    ['label', 'label'],
  ], {
    get value() {
      return n.get_attr(this[ID], 'value') ?? this.textContent.trim();
    },
    set value(v) {
      n.set_attr(this[ID], 'value', String(v));
    },
    get text() {
      return this.textContent;
    },
  });
  defineTag('HTMLButtonElement', ['button'], [...formProps, ['type', 'type']], {
    get form() {
      return this.closest('form');
    },
    get value() {
      return n.get_attr(this[ID], 'value') ?? '';
    },
    set value(v) {
      n.set_attr(this[ID], 'value', String(v));
    },
  });
  defineTag('HTMLFormElement', ['form'], [
    ['action', 'action', 'url'],
    ['method', 'method'],
    ['name', 'name'],
    ['target', 'target'],
    ['enctype', 'enctype'],
    ['noValidate', 'novalidate', 'bool'],
  ], {
    get elements() {
      return this.querySelectorAll('input, select, textarea, button');
    },
    submit() {
      unsupported('form submission');
    },
    requestSubmit() {
      unsupported('form submission');
    },
    reset() {},
    checkValidity() {
      return true;
    },
    reportValidity() {
      return true;
    },
  });
  defineTag('HTMLLabelElement', ['label'], [['htmlFor', 'for']], {
    get control() {
      const f = this.htmlFor;
      return f ? document.getElementById(f) : this.querySelector('input, select, textarea, button');
    },
  });
  defineTag('HTMLTemplateElement', ['template'], [], {
    get content() {
      return wrap(n.template_content(this[ID]));
    },
  });
  defineTag('HTMLIFrameElement', ['iframe'], [['src', 'src', 'url'], ['name', 'name'], ['title', 'title']], {
    get contentWindow() {
      return unsupported('iframes');
    },
    get contentDocument() {
      return unsupported('iframes');
    },
  });
  defineTag('HTMLCanvasElement', ['canvas'], [['width', 'width', 'int'], ['height', 'height', 'int']], {
    getContext() {
      unsupported('canvas');
    },
    toDataURL() {
      unsupported('canvas');
    },
    toBlob() {
      unsupported('canvas');
    },
  });
  const media = {
    play() {
      unsupported('media playback');
    },
    pause() {},
    load() {},
    canPlayType() {
      return '';
    },
    get paused() {
      return true;
    },
  };
  defineTag('HTMLMediaElement', [], [['src', 'src', 'url']], media);
  defineTag('HTMLVideoElement', ['video'], [['src', 'src', 'url'], ['poster', 'poster', 'url']], media);
  defineTag('HTMLAudioElement', ['audio'], [['src', 'src', 'url']], media);
  defineTag('HTMLDialogElement', ['dialog'], [['open', 'open', 'bool']], {
    show() {
      this.setAttribute('open', '');
    },
    showModal() {
      this.setAttribute('open', '');
    },
    close() {
      this.removeAttribute('open');
    },
  });
  defineTag('HTMLDetailsElement', ['details'], [['open', 'open', 'bool']]);
  defineTag('HTMLMetaElement', ['meta'], [['name', 'name'], ['content', 'content'], ['httpEquiv', 'http-equiv']]);
  defineTag('HTMLStyleElement', ['style'], [['media', 'media'], ['type', 'type']], {
    get sheet() {
      return null;
    },
  });
  defineTag('HTMLHtmlElement', ['html']);
  defineTag('HTMLHeadElement', ['head']);
  defineTag('HTMLBodyElement', ['body']);
  defineTag('HTMLTitleElement', ['title'], [], {
    get text() {
      return this.textContent;
    },
    set text(v) {
      this.textContent = v;
    },
  });
  defineTag('HTMLDivElement', ['div']);
  defineTag('HTMLSpanElement', ['span']);
  defineTag('HTMLParagraphElement', ['p']);
  defineTag('HTMLHeadingElement', ['h1', 'h2', 'h3', 'h4', 'h5', 'h6']);
  defineTag('HTMLUListElement', ['ul']);
  defineTag('HTMLOListElement', ['ol'], [['start', 'start', 'int'], ['reversed', 'reversed', 'bool']]);
  defineTag('HTMLLIElement', ['li']);
  defineTag('HTMLTableElement', ['table']);
  defineTag('HTMLTableRowElement', ['tr']);
  defineTag('HTMLTableCellElement', ['td', 'th'], [['colSpan', 'colspan', 'int'], ['rowSpan', 'rowspan', 'int']]);
  defineTag('HTMLTableSectionElement', ['thead', 'tbody', 'tfoot']);
  defineTag('HTMLBRElement', ['br']);
  defineTag('HTMLHRElement', ['hr']);
  defineTag('HTMLPreElement', ['pre']);
  defineTag('HTMLSourceElement', ['source'], [['src', 'src', 'url'], ['srcset', 'srcset'], ['type', 'type']]);
  defineTag('HTMLUnknownElement', []);

  class SVGElement extends Element {}
  const SVG_TAGS = new Set(['svg', 'path', 'g', 'circle', 'rect', 'line', 'polyline', 'polygon', 'ellipse', 'use', 'defs', 'symbol', 'text', 'tspan', 'lineargradient', 'radialgradient', 'stop', 'clippath', 'mask', 'pattern', 'image', 'foreignobject']);

  function elementClass(tag) {
    const t = tag || '';
    if (tagClasses.has(t)) return tagClasses.get(t);
    if (SVG_TAGS.has(t.toLowerCase())) return SVGElement;
    return HTMLElement;
  }

  // The document.

  let currentScript = null;
  let readyState = 'loading';

  class Document extends Node {
    constructor() {
      super();
      unsupported('new Document()');
    }
    get documentElement() {
      return this.firstElementChild;
    }
    get head() {
      const html = this.documentElement;
      return (html && html.children.find((c) => c.localName === 'head')) || null;
    }
    get body() {
      const html = this.documentElement;
      return (html && html.children.find((c) => c.localName === 'body' || c.localName === 'frameset')) || null;
    }
    get title() {
      const t = this.querySelector('title');
      return t ? t.textContent.replace(/\s+/g, ' ').trim() : '';
    }
    set title(v) {
      let t = this.querySelector('title');
      if (!t) {
        t = this.createElement('title');
        (this.head || this.documentElement).appendChild(t);
      }
      t.textContent = v;
    }
    get URL() {
      return n.page_url();
    }
    get documentURI() {
      return n.page_url();
    }
    get location() {
      return location;
    }
    set location(v) {
      location.href = v;
    }
    get domain() {
      return location.hostname;
    }
    get referrer() {
      return '';
    }
    get cookie() {
      return n.cookie();
    }
    set cookie(v) {
      n.set_cookie(String(v));
    }
    get readyState() {
      return readyState;
    }
    get currentScript() {
      return currentScript;
    }
    get defaultView() {
      return global;
    }
    get activeElement() {
      return activeElement || this.body;
    }
    get compatMode() {
      return 'CSS1Compat';
    }
    get characterSet() {
      return 'UTF-8';
    }
    get charset() {
      return 'UTF-8';
    }
    get contentType() {
      return 'text/html';
    }
    get hidden() {
      return false;
    }
    get visibilityState() {
      return 'visible';
    }
    get doctype() {
      return null;
    }
    get forms() {
      return this.querySelectorAll('form');
    }
    get images() {
      return this.querySelectorAll('img');
    }
    get links() {
      return this.querySelectorAll('a[href], area[href]');
    }
    get scripts() {
      return this.querySelectorAll('script');
    }
    get fonts() {
      return { ready: Promise.resolve(), check: () => true, load: () => Promise.resolve([]), addEventListener() {}, forEach() {} };
    }
    get implementation() {
      return {
        hasFeature: () => true,
        createHTMLDocument: () => unsupported('createHTMLDocument'),
      };
    }
    hasFocus() {
      return true;
    }
    getElementById(id) {
      return wrap(n.by_id(0, String(id)));
    }
    getElementsByName(name) {
      return this.querySelectorAll(`[name="${String(name).replace(/"/g, '\\"')}"]`);
    }
    createElement(name) {
      return wrap(guard(() => n.create(1, String(name)))());
    }
    createElementNS(ns, qname) {
      const local = String(qname).split(':').pop();
      const html = ns === 'http://www.w3.org/1999/xhtml';
      return wrap(n.create(html ? 1 : 2, local));
    }
    createTextNode(data) {
      return new Text(data);
    }
    createComment(data) {
      return new Comment(data);
    }
    createDocumentFragment() {
      return new DocumentFragment();
    }
    createEvent() {
      return new Event('');
    }
    createRange() {
      unsupported('ranges');
    }
    createTreeWalker() {
      unsupported('tree walkers');
    }
    importNode(node, deep) {
      return node.cloneNode(deep);
    }
    adoptNode(node) {
      return node;
    }
    write() {
      unsupported('document.write');
    }
    writeln() {
      unsupported('document.write');
    }
    open() {
      unsupported('document.open');
    }
    close() {}
    elementFromPoint() {
      layout();
    }
    elementsFromPoint() {
      layout();
    }
    getSelection() {
      return unsupported('selection');
    }
    execCommand() {
      return unsupported('execCommand');
    }
  }
  mixin(Document, parentNodeMethods);

  const document = Object.create(Document.prototype);
  adopt(document, 0);

  // URL and URLSearchParams.

  const PARTS = Symbol('parts');
  const URL_FIELDS = ['href', 'protocol', 'username', 'password', 'host', 'hostname', 'port', 'pathname', 'search', 'hash', 'origin'];

  class URLSearchParams {
    constructor(init = '') {
      this.list = [];
      this.url = null;
      if (init instanceof URLSearchParams) this.list = init.list.map((p) => p.slice());
      else if (typeof init === 'object' && init !== null) {
        const entries = typeof init[Symbol.iterator] === 'function' ? init : Object.entries(init);
        for (const [k, v] of entries) this.list.push([String(k), String(v)]);
      } else {
        const s = String(init).replace(/^\?/, '');
        for (const part of s.split('&')) {
          if (!part) continue;
          const i = part.indexOf('=');
          const k = i < 0 ? part : part.slice(0, i);
          const v = i < 0 ? '' : part.slice(i + 1);
          this.list.push([decodeForm(k), decodeForm(v)]);
        }
      }
    }
    update() {
      if (this.url) this.url.search = this.toString();
    }
    get size() {
      return this.list.length;
    }
    append(k, v) {
      this.list.push([String(k), String(v)]);
      this.update();
    }
    delete(k) {
      this.list = this.list.filter(([key]) => key !== String(k));
      this.update();
    }
    get(k) {
      const p = this.list.find(([key]) => key === String(k));
      return p ? p[1] : null;
    }
    getAll(k) {
      return this.list.filter(([key]) => key === String(k)).map((p) => p[1]);
    }
    has(k) {
      return this.list.some(([key]) => key === String(k));
    }
    set(k, v) {
      const key = String(k);
      const i = this.list.findIndex(([x]) => x === key);
      if (i < 0) this.list.push([key, String(v)]);
      else {
        this.list[i][1] = String(v);
        this.list = this.list.filter(([x], j) => x !== key || j === i);
      }
      this.update();
    }
    sort() {
      this.list.sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0));
      this.update();
    }
    forEach(cb, thisArg) {
      for (const [k, v] of this.list) cb.call(thisArg, v, k, this);
    }
    keys() {
      return this.list.map((p) => p[0])[Symbol.iterator]();
    }
    values() {
      return this.list.map((p) => p[1])[Symbol.iterator]();
    }
    entries() {
      return this.list.map((p) => p.slice())[Symbol.iterator]();
    }
    [Symbol.iterator]() {
      return this.entries();
    }
    toString() {
      return this.list.map(([k, v]) => encodeForm(k) + '=' + encodeForm(v)).join('&');
    }
  }

  function encodeForm(s) {
    return encodeURIComponent(s).replace(/%20/g, '+').replace(/[!'()~]/g, (c) => '%' + c.charCodeAt(0).toString(16).toUpperCase());
  }
  function decodeForm(s) {
    try {
      return decodeURIComponent(s.replace(/\+/g, ' '));
    } catch (_) {
      return s;
    }
  }

  class URL {
    constructor(input, base) {
      const parts = n.parse_url(String(input), base === undefined ? null : String(base));
      if (!parts) throw new TypeError(`Failed to construct 'URL': Invalid URL`);
      this[PARTS] = parts;
      this.params = null;
    }
    static canParse(input, base) {
      return !!n.parse_url(String(input), base === undefined ? null : String(base));
    }
    static parse(input, base) {
      return URL.canParse(input, base) ? new URL(input, base) : null;
    }
    static createObjectURL() {
      return unsupported('blob urls');
    }
    static revokeObjectURL() {}
    reparse(href) {
      const parts = n.parse_url(href, null);
      if (parts) this[PARTS] = parts;
      if (this.params) {
        const fresh = new URLSearchParams(this.search);
        this.params.list = fresh.list;
      }
    }
    get searchParams() {
      if (!this.params) {
        this.params = new URLSearchParams(this.search);
        this.params.url = this;
      }
      return this.params;
    }
    set href(v) {
      const parts = n.parse_url(String(v), null);
      if (!parts) throw new TypeError('Invalid URL');
      this.reparse(parts[0]);
    }
    set search(v) {
      let s = String(v);
      if (s && !s.startsWith('?')) s = '?' + s;
      if (s === '?') s = '';
      const p = this[PARTS];
      this.reparse(p[10] + p[7] + s + p[9]);
    }
    set hash(v) {
      let s = String(v);
      if (s && !s.startsWith('#')) s = '#' + s;
      const p = this[PARTS];
      this.reparse(p[0].replace(/#.*$/, '') + s);
    }
    set pathname(v) {
      const p = this[PARTS];
      const path = String(v).startsWith('/') ? String(v) : '/' + v;
      this.reparse(p[10] + path + p[8] + p[9]);
    }
    toString() {
      return this.href;
    }
    toJSON() {
      return this.href;
    }
  }
  URL_FIELDS.forEach((field, i) => {
    const d = Object.getOwnPropertyDescriptor(URL.prototype, field) || {};
    Object.defineProperty(URL.prototype, field, {
      configurable: true,
      get() {
        return this[PARTS][i];
      },
      set:
        d.set ||
        function (v) {
          const u = new URL(this.href);
          // Fields without a setter of their own are rebuilt through `href`.
          const p = u[PARTS].slice();
          p[i] = String(v);
          this.href = `${p[1]}//${p[4]}${p[7]}${p[8]}${p[9]}`;
        },
    });
  });

  // Location and history.

  const location = {};
  URL_FIELDS.forEach((field, i) => {
    Object.defineProperty(location, field, {
      enumerable: true,
      get() {
        return n.parse_url(n.page_url(), null)[i];
      },
      set(v) {
        if (field === 'hash') {
          const u = new URL(n.page_url());
          u.hash = v;
          n.set_page_url(u.href);
          return;
        }
        unsupported('navigation from script');
      },
    });
  });
  Object.assign(location, {
    assign() {
      unsupported('navigation from script');
    },
    replace() {
      unsupported('navigation from script');
    },
    reload() {
      unsupported('navigation from script');
    },
    toString() {
      return n.page_url();
    },
    ancestorOrigins: list([]),
  });

  let historyState = null;
  const history = {
    get length() {
      return 1;
    },
    get state() {
      return historyState;
    },
    scrollRestoration: 'auto',
    pushState(state, _title, url) {
      if (url !== undefined && url !== null) guard(() => n.set_page_url(String(url)))();
      historyState = state;
    },
    replaceState(state, _title, url) {
      if (url !== undefined && url !== null) guard(() => n.set_page_url(String(url)))();
      historyState = state;
    },
    back() {
      unsupported('history navigation');
    },
    forward() {
      unsupported('history navigation');
    },
    go() {
      unsupported('history navigation');
    },
  };

  // Timers on a virtual clock. js.rs calls `step` until it returns false.

  const timers = new Map();
  let timerSeq = 0;
  let nextTimer = 1;
  const VIRTUAL_LIMIT = 10000;

  function addTimer(fn, ms, args, repeat) {
    if (typeof fn !== 'function') {
      const code = String(fn);
      fn = () => (0, eval)(code);
    }
    const delay = Math.max(0, Number(ms) || 0);
    const id = nextTimer++;
    timers.set(id, { due: clock + delay, seq: timerSeq++, fn, args, repeat: repeat ? Math.max(delay, 1) : 0 });
    return id;
  }

  function step() {
    let pick = null;
    let pickId = 0;
    for (const [id, t] of timers) {
      if (!pick || t.due < pick.due || (t.due === pick.due && t.seq < pick.seq)) {
        pick = t;
        pickId = id;
      }
    }
    if (!pick || pick.due > VIRTUAL_LIMIT) {
      timers.clear();
      return false;
    }
    clock = Math.max(clock, pick.due);
    if (pick.repeat) {
      pick.due += pick.repeat;
      pick.seq = timerSeq++;
    } else timers.delete(pickId);
    try {
      pick.fn.apply(global, pick.args);
    } catch (e) {
      report(e);
    }
    return true;
  }

  // Storage, in memory for one page load. Persistent storage comes with tandem-session.

  class Storage {
    constructor() {
      Object.defineProperty(this, 'map', { value: new Map() });
    }
    get length() {
      return this.map.size;
    }
    key(i) {
      return [...this.map.keys()][i] ?? null;
    }
    getItem(k) {
      return this.map.has(String(k)) ? this.map.get(String(k)) : null;
    }
    setItem(k, v) {
      this.map.set(String(k), String(v));
    }
    removeItem(k) {
      this.map.delete(String(k));
    }
    clear() {
      this.map.clear();
    }
  }

  // Observers that need layout or a live mutation queue are inert. Their callbacks never
  // run, which matches a page that is never scrolled or resized.

  class InertObserver {
    constructor(cb) {
      if (typeof cb !== 'function') throw new TypeError('callback is not a function');
    }
    observe() {}
    unobserve() {}
    disconnect() {}
    takeRecords() {
      return [];
    }
  }
  class MutationObserver extends InertObserver {}
  class IntersectionObserver extends InertObserver {}
  class ResizeObserver extends InertObserver {}
  class PerformanceObserver extends InertObserver {}
  PerformanceObserver.supportedEntryTypes = [];

  function blocked(what) {
    return class {
      constructor() {
        unsupported(what);
      }
    };
  }

  class XMLHttpRequest extends EventTarget {
    constructor() {
      super();
      this.readyState = 0;
    }
    open() {
      this.readyState = 1;
    }
    setRequestHeader() {}
    send() {
      unsupported('XMLHttpRequest');
    }
    abort() {}
  }

  function atob(s) {
    const chars = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
    const str = String(s).replace(/[\t\n\f\r ]/g, '').replace(/=+$/, '');
    if (str.length % 4 === 1 || /[^A-Za-z0-9+/]/.test(str)) {
      throw new DOMException('invalid base64', 'InvalidCharacterError');
    }
    let out = '';
    let buf = 0;
    let bits = 0;
    for (const c of str) {
      buf = (buf << 6) | chars.indexOf(c);
      bits += 6;
      if (bits >= 8) {
        bits -= 8;
        out += String.fromCharCode((buf >> bits) & 0xff);
      }
    }
    return out;
  }

  function btoa(s) {
    const chars = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
    const str = String(s);
    let out = '';
    for (let i = 0; i < str.length; i += 3) {
      const codes = [str.charCodeAt(i), str.charCodeAt(i + 1), str.charCodeAt(i + 2)];
      if (codes.some((c) => c > 255)) throw new DOMException('not latin1', 'InvalidCharacterError');
      const [a, b, c] = codes;
      const triple = (a << 16) | ((b || 0) << 8) | (c || 0);
      out += chars[(triple >> 18) & 63] + chars[(triple >> 12) & 63];
      out += i + 1 < str.length ? chars[(triple >> 6) & 63] : '=';
      out += i + 2 < str.length ? chars[triple & 63] : '=';
    }
    return out;
  }

  function matchMedia(query) {
    const q = String(query);
    const width = 1280;
    const evaluate = () => {
      const min = /min-width:\s*(\d+)px/.exec(q);
      const max = /max-width:\s*(\d+)px/.exec(q);
      if (!min && !max) return /prefers-color-scheme:\s*light/.test(q);
      return (!min || width >= +min[1]) && (!max || width <= +max[1]);
    };
    return {
      matches: evaluate(),
      media: q,
      onchange: null,
      addListener() {},
      removeListener() {},
      addEventListener() {},
      removeEventListener() {},
      dispatchEvent: () => true,
    };
  }

  const consoleLevels = { debug: 0, log: 1, info: 1, trace: 0, dir: 0, table: 0, warn: 2, error: 2, assert: 2 };
  const console = {};
  for (const [name, level] of Object.entries(consoleLevels)) {
    console[name] = (...args) => {
      if (name === 'assert') {
        if (args.shift()) return;
      }
      n.log(level, args.map((a) => (typeof a === 'string' ? a : safeString(a))).join(' '));
    };
  }
  for (const name of ['group', 'groupCollapsed', 'groupEnd', 'time', 'timeEnd', 'timeLog', 'count', 'countReset', 'clear']) {
    console[name] = () => {};
  }
  function safeString(a) {
    try {
      return typeof a === 'object' ? JSON.stringify(a) : String(a);
    } catch (_) {
      return String(a);
    }
  }

  const navigator = {
    userAgent: n.user_agent(),
    appName: 'Netscape',
    appVersion: n.user_agent().replace(/^Mozilla\//, ''),
    vendor: '',
    platform: 'MacIntel',
    language: 'en-US',
    languages: ['en-US', 'en'],
    cookieEnabled: true,
    onLine: true,
    hardwareConcurrency: 8,
    maxTouchPoints: 0,
    webdriver: false,
    doNotTrack: null,
    sendBeacon: () => true,
    javaEnabled: () => false,
  };

  const performance = {
    now: perfNow,
    timeOrigin: startTime,
    mark() {},
    measure() {},
    clearMarks() {},
    clearMeasures() {},
    getEntries: () => [],
    getEntriesByType: () => [],
    getEntriesByName: () => [],
    timing: { navigationStart: startTime },
  };

  const screen = { width: 1440, height: 900, availWidth: 1440, availHeight: 875, colorDepth: 24, pixelDepth: 24, orientation: { type: 'landscape-primary', angle: 0, addEventListener() {} } };

  const customElements = {
    define() {
      unsupported('custom elements');
    },
    get() {
      return undefined;
    },
    whenDefined() {
      return new Promise(() => {});
    },
    upgrade() {},
  };

  function Image(width, height) {
    const img = document.createElement('img');
    if (width !== undefined) img.setAttribute('width', String(width));
    if (height !== undefined) img.setAttribute('height', String(height));
    return img;
  }
  Image.prototype = global.HTMLImageElement.prototype;

  function Option(text = '', value, selected) {
    const o = document.createElement('option');
    o.textContent = text;
    if (value !== undefined) o.setAttribute('value', String(value));
    if (selected) o.setAttribute('selected', '');
    return o;
  }
  Option.prototype = global.HTMLOptionElement.prototype;

  // Install the window.

  Object.assign(global, eventTargetMethods);
  const values = {
    window: global,
    self: global,
    top: global,
    parent: global,
    frames: global,
    opener: null,
    frameElement: null,
    closed: false,
    name: '',
    length: 0,
    origin: n.parse_url(n.page_url(), null)[10],
    isSecureContext: n.page_url().startsWith('https:'),
    document,
    location,
    history,
    navigator,
    performance,
    screen,
    console,
    customElements,
    localStorage: new Storage(),
    sessionStorage: new Storage(),
    innerWidth: 1280,
    innerHeight: 800,
    outerWidth: 1280,
    outerHeight: 880,
    devicePixelRatio: 2,
    scrollX: 0,
    scrollY: 0,
    pageXOffset: 0,
    pageYOffset: 0,
    screenX: 0,
    screenY: 0,
    visualViewport: null,
    EventTarget,
    Node,
    Element,
    HTMLElement,
    SVGElement,
    CharacterData,
    Text,
    Comment,
    Document,
    HTMLDocument: Document,
    DocumentFragment,
    DOMTokenList,
    DOMException,
    Event,
    CustomEvent,
    UIEvent,
    MouseEvent,
    PointerEvent,
    KeyboardEvent,
    FocusEvent,
    InputEvent,
    ErrorEvent,
    PopStateEvent,
    ProgressEvent,
    URL,
    URLSearchParams,
    Storage,
    MutationObserver,
    IntersectionObserver,
    ResizeObserver,
    PerformanceObserver,
    XMLHttpRequest,
    Image,
    Option,
    WebSocket: blocked('WebSocket'),
    EventSource: blocked('EventSource'),
    Worker: blocked('web workers'),
    SharedWorker: blocked('web workers'),
    setTimeout: (fn, ms, ...args) => addTimer(fn, ms, args, false),
    setInterval: (fn, ms, ...args) => addTimer(fn, ms, args, true),
    clearTimeout: (id) => timers.delete(id),
    clearInterval: (id) => timers.delete(id),
    requestAnimationFrame: (cb) => addTimer(() => cb(perfNow()), 16, [], false),
    cancelAnimationFrame: (id) => timers.delete(id),
    requestIdleCallback: (cb) => addTimer(() => cb({ didTimeout: false, timeRemaining: () => 50 }), 1, [], false),
    cancelIdleCallback: (id) => timers.delete(id),
    queueMicrotask: (cb) =>
      Promise.resolve().then(() => {
        try {
          cb();
        } catch (e) {
          report(e);
        }
      }),
    atob,
    btoa,
    matchMedia,
    fetch: () => unsupported('fetch from script'),
    getComputedStyle: () => unsupported('computed style'),
    alert: () => unsupported('dialog'),
    confirm: () => unsupported('dialog'),
    prompt: () => unsupported('dialog'),
    print: () => unsupported('print'),
    open: () => unsupported('window.open'),
    close() {},
    focus() {},
    blur() {},
    stop() {},
    scrollTo() {},
    scrollBy() {},
    scroll() {},
    getSelection: () => unsupported('selection'),
    postMessage: () => unsupported('postMessage'),
    reportError: report,
  };
  for (const [k, v] of Object.entries(values)) {
    Object.defineProperty(global, k, { value: v, writable: true, configurable: true, enumerable: k === 'document' });
  }

  // Hooks js.rs calls. Not part of the page's API.

  function inlineHandler(el, type) {
    const code = el && el.getAttribute('on' + type);
    if (!code) return;
    try {
      new Function('event', code).call(el, new Event(type));
    } catch (e) {
      report(e);
    }
  }

  Object.defineProperty(global, '__tandemHooks', {
    value: Object.freeze({
      current(id) {
        currentScript = id >= 0 ? wrap(id) : null;
      },
      interactive() {
        readyState = 'interactive';
        document.dispatchEvent(new Event('readystatechange'));
        document.dispatchEvent(new Event('DOMContentLoaded', { bubbles: true }));
        return true;
      },
      complete() {
        readyState = 'complete';
        document.dispatchEvent(new Event('readystatechange'));
        const ev = new Event('load');
        ev.target = document;
        fire(global, ev, false);
        inlineHandler(document.body, 'load');
        global.dispatchEvent(new Event('pageshow'));
        return true;
      },
      step,
      scriptEvent(id, type) {
        const el = wrap(id);
        if (el) el.dispatchEvent(new Event(type));
        return true;
      },
    }),
  });
})(globalThis);
