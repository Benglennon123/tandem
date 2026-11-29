// task: ui-random-ids
// The agent's first look. Buttons that share a name say whose they are with `near`,
// so the interactive snapshot is enough.
const tab = tandem.openTab();
tandem.navigate(tab, params.url);
return { tab, text: tandem.snapshot(tab).text };
