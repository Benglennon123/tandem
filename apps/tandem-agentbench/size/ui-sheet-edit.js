// task: ui-sheet
// Fix the wrong totals: find each row by SKU and type the right one into its Total
// cell, which opens the cell's editor and commits it, all in one run.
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
  tandem.typeText(tab, row.children[total].ref, want.toFixed(2));
  fixed.push(row.children[1].name);
}
tandem.waitFor(tab, { text: 'All changes saved' });
return fixed;
