// task: chore-bulk
// A paginated read: one customer's rows across all 8 pages, as agents loop it.
const tab = tandem.openTab();
const rows = [];
for (let page = 1; page <= 8; page++) {
  tandem.navigate(tab, params.url.replace('page-1', `page-${page}`));
  for (const row of tandem.find(tandem.snapshot(tab), { role: 'row', name: 'Kofi Mensah' })) {
    rows.push(`${page}: ${row.name}`);
  }
}
return rows;
