// task: ui-nested-menu
// The agent's first look at a menubar three levels deep.
const tab = tandem.openTab();
tandem.navigate(tab, params.url);
return { tab, text: tandem.snapshot(tab).text };
