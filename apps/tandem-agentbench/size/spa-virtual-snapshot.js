// task: spa-virtual
// The agent's first look: the head of a virtualized list of 5,000 rows.
const tab = tandem.openTab();
tandem.navigate(tab, params.url);
return { tab, text: tandem.snapshot(tab).text };
