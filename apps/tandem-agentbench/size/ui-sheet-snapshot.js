// task: ui-sheet
// The agent's first look at a 300 row spreadsheet grid whose cells are not inputs.
// Today it shows only the grid, with no rows or cells to act on. A fix makes it grow.
const tab = tandem.openTab();
tandem.navigate(tab, params.url);
return { tab, text: tandem.snapshot(tab).text };
