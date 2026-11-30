// task: read-reference
// The agent's first look at a 1 MB config reference of about 2,400 settings.
const tab = tandem.openTab();
tandem.navigate(tab, params.url);
return { tab, text: tandem.snapshot(tab).text };
