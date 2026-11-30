// task: ui-iframe-signup
// Frames that break agent tools: cross-site frames nested, sandboxed, inline, lazy,
// below the fold, scaled, scrolled, late, in shadow DOM or moving site, plus a closed
// shadow root. Each case types a code and clicks Save, and must read back "Saved 42".
// The result is one word per case, so a regression shows as a size change.
const base = params.url.replace(/\/ui\/iframe-signup\.html$/, "");
const cases = ["nested", "sandboxed", "srcdoc", "lazy", "below", "scaled", "scrolled-frame",
  "late", "shadow", "closed", "hop", "plain"];
const out = {};
for (const name of cases) {
  const tab = tandem.openTab();
  try {
    tandem.navigate(tab, `${base}/frames/${name}.html`);
    const ref = (role, label) => {
      const node = tandem.find(tandem.snapshot(tab, { mode: "full" }), { role, name: label })[0];
      if (!node) throw new Error(`no ${role} "${label}"`);
      return node.ref;
    };
    if (name === "hop") tandem.click(tab, ref("link", "Continue to step two"));
    tandem.waitFor(tab, { text: "Code" });
    tandem.typeText(tab, ref("textbox", "Code"), "42");
    tandem.click(tab, ref("button", "Save"));
    tandem.waitFor(tab, { text: "Saved 42" });
    if (name === "plain") {
      tandem.click(tab, ref("button", "Delete"));
      tandem.handleDialog(tab, true);
      tandem.waitFor(tab, { text: "Deleted" });
    }
    out[name] = "ok";
  } catch (e) {
    out[name] = String(e).slice(0, 160);
  }
}
return out;
