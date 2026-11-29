// task: ui-random-ids
// Two clicks, each returning a diff. The cards have no role of their own, so `near`
// cannot tie a button to its person. Like agents, this reads the full snapshot and
// takes the nth Approve or Deny for the nth person on the page.
const tab = tandem.openTab();
tandem.navigate(tab, params.url);
const people = ['Grace Hopper (', 'Grace Hooper (', 'Alan Turing (', 'Alan Tuning (', 'Ada Lovelace (', 'Linus Pauling ('];
const decide = (name, who) => {
  const full = tandem.snapshot(tab, { mode: 'full' });
  const order = people.slice().sort((a, b) => full.text.indexOf(a) - full.text.indexOf(b));
  const target = tandem.find(full, { role: 'button', name })[order.indexOf(who)];
  tandem.scroll(tab, { to: 'into_view', ref: target.ref });
  return tandem.click(tab, target.ref);
};
return { approved: decide('Approve', 'Grace Hopper ('), denied: decide('Deny', 'Alan Turing (') };
