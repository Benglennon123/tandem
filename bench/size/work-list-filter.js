// task: work-list
// Filter, then read every page, as agents write it with no tab and refs named by role
// and name. The size is the rows that come back.
tandem.navigate(params.url);
tandem.waitFor({ text: 'INC' });
tandem.selectOption({ role: 'combobox', name: 'Field' }, 'Assignment group');
tandem.typeText({ role: 'textbox', name: 'Value' }, 'Network');
tandem.click({ role: 'button', name: 'Run filter' });
const rows = [];
for (;;) {
  rows.push(...tandem.find(tandem.snapshot(), { role: 'row', name: 'Critical' }).map((r) => r.name));
  const next = tandem.locate({ role: 'button', name: 'Next' });
  if (next.states?.includes('disabled')) break;
  tandem.click(next.ref);
}
return rows;
