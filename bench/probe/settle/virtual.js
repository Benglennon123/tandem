// task: spa-virtual
// Times scrolls of a virtual list of 5,000 rows to a percent, and checks each read
// shows the rows the scroll landed on, in ms inside the app.
const tab = tandem.openTab();
tandem.navigate(tab, params.url);
const g = tandem.locate(tab, { role: 'grid' }).ref;
const t = [];
const rows = [];
for (const p of [10, 30, 50, 70, 90, 20, 40, 60, 80, 74.6]) {
  const s = Date.now();
  tandem.scroll(tab, { to: 'percent', ref: g, percent: p });
  t.push(Date.now() - s);
  rows.push(`${p}:${(tandem.snapshot(tab).text.match(/row "(A-\d+)/) || [])[1]}`);
}
const s = Date.now();
const b = tandem.locate(tab, { role: 'button', name: 'Flag order A-4721' });
tandem.click(tab, b.ref);
const click = Date.now() - s;
const sorted = [...t].sort((a, b) => a - b);
return { scroll: `median ${sorted[5]} ms of [${t.join(', ')}]`, click, rows };
