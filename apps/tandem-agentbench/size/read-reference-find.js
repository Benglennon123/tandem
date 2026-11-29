// task: read-reference
// One setting read from the huge page by query, then its changelog entry.
const tab = tandem.openTab();
tandem.navigate(tab, params.url);
const setting = tandem.snapshot(tab, { query: 'cache.ttl_seconds' }).text;
tandem.navigate(tab, './changelog.html');
return { setting, changelog: tandem.snapshot(tab, { mode: 'full', query: 'cache.ttl_seconds' }).text };
