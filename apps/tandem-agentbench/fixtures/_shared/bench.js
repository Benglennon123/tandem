// Records what the agent did to the fixture server, for this run only.
// Pages call bench.set, bench.push and bench.inc with a dotted key.
(function () {
  var base = '{{BASE}}';
  function record(op, key, value) {
    return fetch(base + '/__record', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ op: op, key: key, value: value === undefined ? null : value }),
      keepalive: true
    });
  }
  window.bench = {
    base: base,
    set: function (key, value) { return record('set', key, value); },
    push: function (key, value) { return record('push', key, value); },
    inc: function (key, by) { return record('inc', key, by === undefined ? 1 : by); },
    state: function (key) {
      return fetch(base + '/__state?key=' + encodeURIComponent(key)).then(function (r) { return r.json(); });
    }
  };
})();
