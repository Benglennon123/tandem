// task: form-text
// Times each kind of action on the contact form, in ms inside the app, five times
// each where it can repeat. No model. For tuning how long actions wait to settle.
const t = {};
const time = (name, f) => {
  const s = Date.now();
  const r = f();
  (t[name] = t[name] || []).push(Date.now() - s);
  return r;
};
const tab = tandem.openTab();
time('navigate', () => tandem.navigate(tab, params.url));
const name = tandem.locate(tab, { role: 'textbox', name: 'Full name' }).ref;
const msg = tandem.locate(tab, { role: 'textbox', name: 'Message' }).ref;
const topic = tandem.locate(tab, { role: 'combobox', name: 'Topic' }).ref;
const send = tandem.locate(tab, { role: 'button', name: 'Send message' }).ref;
const opts = ['Billing', 'Moving house', 'Report an outage', 'General question', 'Billing'];
for (let i = 0; i < 5; i++) {
  time('snapshot', () => tandem.snapshot(tab));
  time('locate', () => tandem.locate(tab, { role: 'textbox', name: 'Email' }));
  time('click', () => tandem.click(tab, name));
  time('hover', () => tandem.hover(tab, send));
  time('typeText', () => tandem.typeText(tab, name, 'Ada Lovelace ' + i));
  time('pressKey', () => tandem.pressKey(tab, 'End', { ref: msg }));
  time('selectOption', () => tandem.selectOption(tab, topic, opts[i]));
  time('fillForm', () => tandem.fillForm(tab, { 'Email': `ada${i}@example.com`, 'Account number': String(1000 + i) }));
  time('scroll', () => tandem.scroll(tab, { to: i % 2 ? 'up' : 'down' }));
  time('evaluate', () => tandem.evaluate(tab, () => document.title));
}
tandem.typeText(tab, msg, 'Hello');
time('click-submit', () => tandem.click(tab, send));
time('back', () => tandem.navigate(tab, { to: 'back' }));
const out = {};
for (const [k, v] of Object.entries(t)) {
  const s = [...v].sort((a, b) => a - b);
  out[k] = `median ${s[Math.floor(s.length / 2)]} ms of [${v.join(', ')}]`;
}
return out;
