// task: read-reference
// A changelog line found by query in the default mode, with the release it is under.
const tab = tandem.openTab();
tandem.navigate(tab, params.url);
tandem.navigate(tab, './changelog.html');
return tandem.snapshot(tab, { query: 'cache.ttl_seconds' }).text;
