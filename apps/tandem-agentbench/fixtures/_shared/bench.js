// Records what the agent did to the fixture server, for this run only.
// Pages call bench.set, bench.push and bench.inc with a dotted key.
(function () {
  var base = '{{BASE}}';
  // The size check seeds Math.random, so a shuffled page lays out the same each run.
  var seed = '{{SEED}}';
  if (/^[0-9]+$/.test(seed)) {
    var s = Number(seed) >>> 0;
    Math.random = function () {
      s = (s + 0x6D2B79F5) >>> 0;
      var t = Math.imul(s ^ (s >>> 15), s | 1);
      t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
  }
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
