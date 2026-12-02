// tandem's helper. Chrome on the Mac leaves an extension that another program
// installed turned off until a person approves it, through a dialog tandem
// cannot show. tandem asks before it installs, so this turns on the extensions
// tandem installed, listed in allowed.json, and no others. See ADR 0047.

async function allowed() {
  const response = await fetch(chrome.runtime.getURL("allowed.json"));
  return new Set(await response.json());
}

async function turnOn(reason) {
  const ids = await allowed();
  for (const extension of await chrome.management.getAll()) {
    if (extension.enabled || !ids.has(extension.id)) continue;
    try {
      await chrome.management.setEnabled(extension.id, true);
      console.log(`tandem: turned on ${extension.id} (${reason})`);
    } catch (error) {
      console.warn(`tandem: could not turn on ${extension.id}: ${error}`);
    }
  }
}

// Chromium installs new extensions shortly after launch, so look again then.
chrome.management.onInstalled.addListener(() => turnOn("installed"));
chrome.runtime.onStartup.addListener(() => turnOn("startup"));
chrome.runtime.onInstalled.addListener(() => turnOn("helper installed"));
turnOn("loaded");
