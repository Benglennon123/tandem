// task: ui-random-ids
// The agent's first look. The interactive snapshot names the buttons but not whose
// they are, so agents read the full one too.
const tab = tandem.openTab();
tandem.navigate(tab, params.url);
return {
  tab,
  text: tandem.snapshot(tab).text,
  full: tandem.snapshot(tab, { mode: 'full' }).text,
};
