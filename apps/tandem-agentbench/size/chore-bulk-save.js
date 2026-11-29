// task: chore-bulk
// One row's change: pick a status, then click Save. Both results carry a diff.
const tab = tandem.openTab();
tandem.navigate(tab, params.url);
const [row] = tandem.find(tandem.snapshot(tab), { role: 'row', name: '#4014 |' });
const [status] = tandem.find(row, { role: 'combobox' });
const [save] = tandem.find(row, { role: 'button', name: 'Save' });
const picked = tandem.selectOption(tab, status.ref, 'Shipped');
const saved = tandem.click(tab, save.ref);
return { picked, saved };
