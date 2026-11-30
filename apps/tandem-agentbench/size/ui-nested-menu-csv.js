// task: ui-nested-menu
// File, then Download, then CSV, as one selectOption through the menu path.
const tab = tandem.openTab();
tandem.navigate(tab, params.url);
tandem.snapshot(tab);
const file = tandem.locate(tab, { role: 'button', name: 'File' }).ref;
return tandem.selectOption(tab, file, ['Download', 'Comma separated values']);
