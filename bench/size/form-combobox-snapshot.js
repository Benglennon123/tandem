// task: form-combobox
// The agent's first look at a task where tandem is even with the baselines.
const tab = tandem.openTab();
tandem.navigate(tab, params.url);
return { tab, text: tandem.snapshot(tab).text };
