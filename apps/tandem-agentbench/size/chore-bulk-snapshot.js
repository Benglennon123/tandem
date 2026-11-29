// task: chore-bulk
// The agent's first look: page 1 of 8 of the orders, whole.
const tab = tandem.openTab();
tandem.navigate(tab, params.url);
return { tab, text: tandem.snapshot(tab).text };
