// task: read-thread
// Click "Load more" until the hidden comments are all shown, then find the decision.
const tab = tandem.openTab();
tandem.navigate(tab, params.url);
const loads = [];
for (let i = 0; i < 10; i++) {
  const more = tandem.find(tandem.snapshot(tab), { role: 'button', name: 'Load more' });
  if (!more.length) break;
  loads.push(tandem.click(tab, more[0].ref));
  tandem.waitFor(tab, { gone: 'Loading' });
}
return { loads: loads.length, decision: tandem.snapshot(tab, { mode: 'full', query: 'Decision' }).text };
