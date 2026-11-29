// task: spa-virtual
// A big list read: jump the grid near the row, page down until it shows, read the
// rows in view, flag it. Every scroll returns a diff.
const tab = tandem.openTab();
tandem.navigate(tab, params.url);
const grid = tandem.locate(tab, { role: 'grid', name: 'Orders' });
const scrolls = [tandem.scroll(tab, { to: 'percent', ref: grid.ref, percent: 74 })];
const name = 'Flag order A-4721';
while (!tandem.find(tandem.snapshot(tab), { role: 'button', name }).length && scrolls.length < 5) {
  scrolls.push(tandem.scroll(tab, { to: 'down', ref: grid.ref, pages: 1 }));
}
const rows = tandem.find(tandem.snapshot(tab), { role: 'row' }).map((r) => r.name);
const [flag] = tandem.find(tandem.snapshot(tab), { role: 'button', name });
return { scrolls, rows, flagged: tandem.click(tab, flag.ref) };
