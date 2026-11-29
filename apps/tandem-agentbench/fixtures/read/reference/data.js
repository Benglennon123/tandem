// The Fernwood configuration reference and changelog, made the same way every run.
// About 2,400 settings and 90 releases. The planted facts: release 4.2 changed the default
// of `cache.ttl_seconds` from 300 to 600. Lookalikes: `cache.ttl_seconds_max` (4.2.1),
// `http.cache.ttl_seconds` (3.9, 60 to 120) and a non-default change to the setting in 4.0.
(function () {
  var r = gen.rng(4242);
  var sections = ['server', 'http', 'tls', 'auth', 'session', 'cache', 'storage', 'index', 'search', 'queue', 'worker', 'scheduler', 'mail', 'webhooks', 'metrics', 'tracing', 'logging', 'audit', 'backup', 'replication', 'cluster', 'gossip', 'raft', 'snapshot', 'compaction', 'blob', 'thumbnail', 'upload', 'download', 'ratelimit', 'cors', 'csp', 'oauth', 'saml', 'ldap', 'plugins', 'scripting', 'ui', 'i18n', 'telemetry'];
  var nouns = ['timeout', 'retries', 'interval', 'limit', 'buffer', 'threads', 'pool', 'batch', 'window', 'depth', 'ratio', 'backoff', 'jitter', 'size', 'count', 'grace', 'delay', 'quota', 'level', 'mode'];
  var mods = ['max', 'min', 'idle', 'read', 'write', 'connect', 'flush', 'sync', 'warm', 'cold', 'soft', 'hard', 'initial', 'per_host', 'per_user', 'burst'];
  var units = ['_seconds', '_ms', '_bytes', '_mb', '', '', '_percent'];
  var verbs = ['Controls', 'Sets', 'Limits', 'Tunes', 'Caps', 'Defines'];
  var what = ['how long a connection may stay idle', 'the number of attempts before an error is reported', 'the size of the in-memory buffer', 'how often the background task runs', 'the upper bound for concurrent work', 'the delay before the first retry', 'how much of the pool may be borrowed at once', 'the granularity of the sliding window'];
  var notes = ['Raising it trades memory for throughput.', 'Values below the default are not recommended in production.', 'It is read at startup, so a change needs a restart.', 'It can be changed at runtime through the admin API.', 'Set it per node in a cluster.', 'It has no effect when the feature is turned off.'];
  var options = [];
  var seen = {};
  sections.forEach(function (sec) {
    var n = gen.int(r, 52, 66);
    for (var i = 0; i < n; i++) {
      var name = sec + '.' + (r() < 0.5 ? gen.pick(r, mods) + '_' : '') + gen.pick(r, nouns) + gen.pick(r, units);
      if (seen[name]) continue;
      seen[name] = 1;
      var major = gen.int(r, 1, 4), minor = gen.int(r, 0, 9);
      options.push({
        name: name,
        text: gen.pick(r, verbs) + ' ' + gen.pick(r, what) + ' for the ' + sec + ' subsystem. ' + gen.pick(r, notes) + ' ' + gen.pick(r, notes),
        type: gen.pick(r, ['integer', 'integer', 'duration', 'boolean', 'string']),
        def: String(gen.int(r, 1, 64) * gen.pick(r, [1, 5, 10, 100])),
        since: major + '.' + minor,
        changed: r() < 0.18 ? gen.int(r, 2, 4) + '.' + gen.int(r, 0, 9) : ''
      });
    }
  });
  function put(o) {
    var at = options.map(function (x) { return x.name; }).indexOf(o.name);
    if (at >= 0) options[at] = o;
    else {
      var sec = o.name.split('.')[0], last = -1;
      options.forEach(function (x, idx) { if (x.name.split('.')[0] === sec) last = idx; });
      options.splice(last + 1, 0, o);
    }
  }
  put({ name: 'cache.ttl_seconds', text: 'How long a cached entry lives before it is fetched again. 0 turns the cache off. Changing it does not expire entries already cached.', type: 'integer', def: '600', since: '1.4', changed: '4.2' });
  put({ name: 'cache.ttl_seconds_max', text: 'The longest TTL a client may ask for with the Cache-Control header. Longer requests are capped to this.', type: 'integer', def: '3600', since: '2.1', changed: '4.2.1' });
  put({ name: 'cache.ttl_jitter_percent', text: 'Spreads expiry by up to this share of the TTL, so entries cached together do not all expire at once.', type: 'integer', def: '10', since: '3.3', changed: '' });
  put({ name: 'http.cache.ttl_seconds', text: 'How long the HTTP layer lets browsers cache static responses. Separate from the application cache in cache.ttl_seconds.', type: 'integer', def: '120', since: '1.0', changed: '3.9' });

  var releases = [];
  var changes = ['Fixed a crash when {o} was set to an empty string.', 'Faster startup when many plugins are installed.', '{o} now defaults to {a}, up from {b}.', 'The admin API reports {o} in the config dump.', 'Deprecated {o}. It will be removed in a later major release.', 'Logs a warning when {o} is below {b}.', 'Fixed a memory leak in the {s} subsystem.', 'Upgraded the bundled TLS library.', '{o} accepts human readable durations such as 5m.', 'Improved error messages for invalid {s} settings.'];
  for (var maj = 1; maj <= 4; maj++) {
    for (var min = 0; min <= (maj === 4 ? 6 : 9); min++) {
      var patches = gen.int(r, 0, 2);
      for (var p = patches; p >= 0; p--) {
        var v = maj + '.' + min + (p ? '.' + p : '');
        var items = [];
        var k = gen.int(r, 5, 14);
        for (var j = 0; j < k; j++) {
          var o = gen.pick(r, options);
          if (o.name.indexOf('cache.ttl') >= 0) continue;
          items.push(gen.pick(r, changes).replace('{o}', '`' + o.name + '`').replace('{s}', o.name.split('.')[0]).replace('{a}', String(gen.int(r, 2, 90) * 10)).replace('{b}', String(gen.int(r, 1, 9) * 10)));
        }
        releases.push({ v: v, items: items });
      }
    }
  }
  function add(v, item) {
    var rel = releases.filter(function (x) { return x.v === v; })[0];
    if (!rel) { rel = { v: v, items: [] }; releases.push(rel); }
    rel.items.splice(Math.min(3, rel.items.length), 0, item);
  }
  add('4.2', '`cache.ttl_seconds` now defaults to 600, up from 300, which halves origin load for most installs.');
  add('4.2.1', 'Restored the default of `cache.ttl_seconds_max` to 3600 after a mistake in 4.2.');
  add('4.0', '`cache.ttl_seconds` accepts 0 to turn the application cache off.');
  add('3.9', '`http.cache.ttl_seconds` default raised from 60 to 120.');
  releases.sort(function (a, b) {
    var x = a.v.split('.').map(Number), y = b.v.split('.').map(Number);
    for (var i = 0; i < 3; i++) { if ((y[i] || 0) !== (x[i] || 0)) return (y[i] || 0) - (x[i] || 0); }
    return 0;
  });
  window.docs = { sections: sections, options: options, releases: releases };
})();
