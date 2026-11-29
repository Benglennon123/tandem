// task: spa-triage
// The triage loop: open 20 emails one by one and read each, as agents do for all 200.
const tab = tandem.openTab();
tandem.navigate(tab, params.url);
const seen = [];
for (let i = 1; i <= 20; i++) {
  tandem.navigate(tab, params.url + '#/inbox/m' + i);
  const s = tandem.snapshot(tab, { mode: 'full' });
  seen.push({ id: 'm' + i, unsubscribe: tandem.find(s, { role: 'link', name: 'Unsubscribe' }).length > 0, invoice: /invoice-\d+\.pdf/.test(s.text) });
}
return seen;
