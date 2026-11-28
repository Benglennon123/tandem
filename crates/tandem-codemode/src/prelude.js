// Code mode prelude. Runs before the host's bindings and the agent's code.
//
// It takes the two natives, `__host` and `__log`, off the global object, then builds
// `console` and the frozen `__codeMode` object the bindings and the runner use.
'use strict';
(() => {
  const host = globalThis.__host;
  const log = globalThis.__log;
  delete globalThis.__host;
  delete globalThis.__log;

  const format = (value) => {
    if (typeof value === 'string') return value;
    if (value instanceof Error) return value.stack || String(value);
    try {
      return JSON.stringify(value) ?? String(value);
    } catch {
      return String(value);
    }
  };
  const write = (level) => (...args) => log(level, args.map(format).join(' '));
  globalThis.console = Object.freeze({
    log: write('log'),
    info: write('info'),
    debug: write('debug'),
    warn: write('warn'),
    error: write('error'),
  });

  let settled;
  const settle = (reply) => {
    settled = JSON.stringify(reply);
  };

  Object.defineProperty(globalThis, '__codeMode', {
    value: Object.freeze({
      // Calls the host. Returns its answer or throws its error.
      call(op, args) {
        const reply = JSON.parse(host(op, JSON.stringify(args ?? [])));
        if ('error' in reply) throw new Error(reply.error);
        return reply.ok;
      },
      // Runs the agent's code and records how it settled.
      start(fn) {
        Promise.resolve()
          .then(fn)
          .then(
            (value) => {
              try {
                settle({ ok: value === undefined ? null : value });
              } catch (e) {
                settle({ error: `the return value is not JSON: ${format(e)}` });
              }
            },
            (e) => settle({ error: format(e) }),
          );
      },
      // The settled result as JSON, or undefined while the code still waits.
      settled() {
        return settled;
      },
    }),
  });
})();
