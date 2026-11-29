// task: ui-nested-menu
// File, then Download, then CSV: three clicks, each returning a diff.
const tab = tandem.openTab();
tandem.navigate(tab, params.url);
const click = (role, name) => tandem.click(tab, tandem.locate(tab, { role, name }).ref);
return {
  file: click('button', 'File'),
  download: click('menuitem', 'Download'),
  csv: click('menuitem', 'Comma separated values'),
};
