// task: ui-random-ids
// Two clicks, each returning a diff. The cards have no role of their own, so `near`
// ties each button to its person by the line of text just before it.
const tab = tandem.openTab();
tandem.navigate(tab, params.url);
const decide = (name, who) => {
  const target = tandem.locate(tab, { role: 'button', name, near: who });
  return tandem.click(tab, target.ref);
};
return { approved: decide('Approve', 'Grace Hopper'), denied: decide('Deny', 'Alan Turing') };
