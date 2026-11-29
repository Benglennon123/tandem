// task: ui-sheet
// Fix the wrong totals: find each row by SKU, double click its Total cell, type the
// right one and press Enter, all in one run.
const tab = tandem.openTab();
tandem.navigate(tab, params.url);
const grid = tandem.find(tandem.snapshot(tab, { mode: 'full' }), { role: 'grid' })[0];
const [header, ...rows] = tandem.find(grid, { role: 'row' });
const col = (name) => header.children.findIndex((c) => c.name === name);
const [units, price, total] = [col('Units'), col('Unit price'), col('Total')];
const num = (cell) => Number(cell.name.replace(/,/g, ''));
const fixed = [];
for (const row of rows.slice(0, 120)) {
  const want = Math.round(num(row.children[units]) * num(row.children[price]) * 100) / 100;
  if (Math.abs(num(row.children[total]) - want) < 0.005) continue;
  tandem.click(tab, row.children[total].ref, { count: 2 });
  const editor = tandem.locate(tab, { role: 'textbox', name: 'Total row' });
  tandem.typeText(tab, editor.ref, want.toFixed(2), { submit: true });
  fixed.push(row.children[1].name);
}
tandem.waitFor(tab, { text: 'All changes saved' });
return fixed;
