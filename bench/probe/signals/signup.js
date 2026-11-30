// task: probe-signals
// Fills the sign-up form the way an agent does, then returns what a bot-detection
// script on the page saw. `tells` names each check that looked automated.
const tab = tandem.openTab();
tandem.navigate(tab, params.url);
tandem.typeText(tab, tandem.locate(tab, { role: "textbox", name: "Full name" }).ref, "Ada Lovelace");
tandem.typeText(tab, tandem.locate(tab, { role: "textbox", name: "Email" }).ref, "ada@example.com");
tandem.typeText(tab, tandem.locate(tab, { role: "textbox", name: "Password" }).ref, "analytical-engine-1843");
tandem.click(tab, tandem.locate(tab, { role: "checkbox", name: "I agree to the terms" }).ref);
tandem.click(tab, tandem.locate(tab, { role: "button", name: "Create account" }).ref);
const s = tandem.evaluate(tab, () => window.__signals());
return {
  tells: s.tells,
  checks: s.checks.map((c) => `${c.tell ? "TELL" : "ok  "} ${c.check}: ${c.seen}`),
  env: s.env,
  clicks: s.clicks,
  typing: s.typing,
};
