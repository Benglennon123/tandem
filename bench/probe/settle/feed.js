// task: spa-scroll
// Times scrolls on a feed that loads more at its end, in ms inside the app.
const t = [];
const tab = tandem.openTab();
tandem.navigate(tab, params.url);
for (let i = 0; i < 4; i++) {
  const s = Date.now();
  const r = tandem.scroll(tab, { to: 'bottom' });
  t.push(`${Date.now() - s} ms ${r.note || ''}`);
}
return t;
