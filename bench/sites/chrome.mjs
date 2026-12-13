// The site suite's Chrome baseline. Visits each site in stock Chrome, on a fresh temp
// profile, and reads it with the same probe tandem runs.
//
//   node bench/sites/chrome.mjs --sites FILE --out FILE [--settle MS] [--chrome APP]
//
// FILE is a JSON array of { name, url, expect, media, step, upload, want }. Writes a JSON array of
// observations in the runner's shape, with mode "chrome". The runner's `sites`
// command calls this with --chrome. It needs Node 22 or later, for fetch and WebSocket.
//
// Fair with tandem: no extensions, no blocker, and only the switches below that keep an
// off-screen window drawing and keep navigator.webdriver false, as in a person's Chrome. It quits with SIGTERM. Like tandem's agent tabs, the page
// gets focus emulation, so players that wait for focus are treated the same.
// Console errors are the same three kinds tandem's log gets: console.error, uncaught
// exceptions and failed loads.
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const timeout = (p, ms, what) => Promise.race([p, sleep(ms).then(() => { throw new Error(`${what} took over ${ms} ms`); })]);

function parseArgs(argv) {
  const out = { settle: 5000, chrome: '/Applications/Google Chrome.app' };
  for (let i = 0; i < argv.length; i += 2) {
    const key = argv[i].replace(/^--/, '');
    out[key] = key === 'settle' ? Number(argv[i + 1]) : argv[i + 1];
  }
  if (!out.sites || !out.out) throw new Error('usage: chrome.mjs --sites FILE --out FILE');
  return out;
}

// Chrome never comes in front of the human's work. It launches through Launch
// Services without activating (`open -g`), its window sits far off screen, and each
// site gets a background tab. Off screen, macOS would count the window hidden, so
// Chrome is told not to throttle hidden windows, timers or renderers. tandem's agent
// tabs draw off screen too and are not throttled, so both are read the same way.
async function launch(app, dir) {
  const args = [
    `--user-data-dir=${dir}`, '--remote-debugging-port=0', '--no-first-run',
    '--no-default-browser-check', '--mute-audio', '--window-size=1280,820',
    '--window-position=-32000,-32000', '--disable-backgrounding-occluded-windows',
    '--disable-renderer-backgrounding', '--disable-background-timer-throttling',
    // Chrome sets navigator.webdriver while DevTools drives it, which bot checks read.
    // A person's Chrome, and tandem, say false, so the baseline does too.
    '--disable-blink-features=AutomationControlled', 'about:blank',
  ];
  execFileSync('open', ['-g', '-j', '-n', '-a', app, '--args', ...args]);
  for (let i = 0; i < 80; i++) {
    try {
      const port = Number(readFileSync(join(dir, 'DevToolsActivePort'), 'utf8').split('\n')[0]);
      const version = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json();
      // The main process runs from Contents/MacOS. Helpers run from the framework, so a
      // looser match could stop a helper and leave Chrome running.
      const main = `^${app.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}/Contents/MacOS/[^/]+ .*--user-data-dir=${dir}( |$)`;
      const pid = spawnSync('pgrep', ['-f', main]).stdout.toString().trim().split('\n')[0];
      if (!Number(pid)) throw new Error('no main process yet');
      return { port, browserWs: version.webSocketDebuggerUrl, pid: Number(pid) };
    } catch (e) { await sleep(250); }
  }
  throw new Error('Chrome did not open its DevTools port');
}

async function stop(pid) {
  if (!pid) return;
  try { process.kill(pid, 'SIGTERM'); } catch (e) { return; }
  for (let i = 0; i < 60; i++) {
    try { process.kill(pid, 0); } catch (e) { return; }
    await sleep(250);
  }
  try { process.kill(pid, 'SIGKILL'); } catch (e) { /* gone */ }
}

// One DevTools connection, to the browser or a page.
async function connect(url) {
  const ws = new WebSocket(url);
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = () => j(new Error('DevTools connection failed')); });
  let id = 0;
  const pending = new Map();
  const listeners = [];
  ws.onmessage = (e) => {
    const m = JSON.parse(e.data);
    if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); return; }
    for (const l of listeners) l(m);
  };
  const send = (method, params = {}) => new Promise((r) => {
    id += 1;
    pending.set(id, r);
    ws.send(JSON.stringify({ id, method, params }));
  });
  return { send, on: (f) => listeners.push(f), close: () => ws.close() };
}

// Checks the window is off screen, and moves it there if Chrome placed it on one.
async function offscreen(browser) {
  const targets = (await browser.send('Target.getTargets')).result?.targetInfos || [];
  const page = targets.find((t) => t.type === 'page');
  if (!page) return;
  const win = (await browser.send('Browser.getWindowForTarget', { targetId: page.targetId })).result;
  if (!win) return;
  if (win.bounds.left > -10000) {
    await browser.send('Browser.setWindowBounds', { windowId: win.windowId, bounds: { left: -32000, top: -32000 } });
  }
  const now = (await browser.send('Browser.getWindowBounds', { windowId: win.windowId })).result?.bounds;
  process.stderr.write(`chrome window at ${now && now.left},${now && now.top}, ${now && now.width}x${now && now.height}\n`);
}

// A new background tab, which never activates Chrome or raises its window.
async function session(browser, port) {
  const made = await timeout(browser.send('Target.createTarget', { url: 'about:blank', background: true }), 10000, 'new tab');
  const targetId = made.result?.targetId;
  if (!targetId) throw new Error('no tab made');
  const page = await connect(`ws://127.0.0.1:${port}/devtools/page/${targetId}`);
  const close = async () => {
    page.close();
    await browser.send('Target.closeTarget', { targetId }).catch(() => {});
  };
  return { ...page, close };
}

const clip = (s) => String(s || '').split('\n')[0].slice(0, 240);

// Records each permission a page asks for and refuses it at once, so Chrome never
// shows a prompt and a device grant can never reach macOS. It runs in every
// document before the page's own script and reports through a marked console line.
// tandem gets no recorder: it shows its own prompt, which no one answers, and logs
// it. So tandem's page waits where Chrome's hears no, which never favours tandem.
const ASK = '__tandem_site_ask:';
const RECORDER = `(() => {
  const ask = (k) => { try { console.debug('${ASK}' + k); } catch (e) {} };
  const no = () => new DOMException('Permission denied', 'NotAllowedError');
  const media = (c) => { if (c && c.video) ask('camera'); if (c && c.audio) ask('microphone'); };
  const md = navigator.mediaDevices;
  if (md) {
    md.getUserMedia = function (c) { media(c); return Promise.reject(no()); };
    md.getDisplayMedia = function () { ask('screen'); return Promise.reject(no()); };
  }
  for (const k of ['getUserMedia', 'webkitGetUserMedia']) {
    if (navigator[k]) navigator[k] = function (c, ok, fail) { media(c); if (typeof fail === 'function') setTimeout(() => fail(no())); };
  }
  if (window.Notification) {
    Notification.requestPermission = function (cb) { ask('notifications'); if (typeof cb === 'function') setTimeout(() => cb('denied')); return Promise.resolve('denied'); };
  }
  const geo = navigator.geolocation;
  if (geo) {
    const fail = (e) => { if (typeof e === 'function') setTimeout(() => e({ code: 1, message: 'User denied Geolocation', PERMISSION_DENIED: 1, POSITION_UNAVAILABLE: 2, TIMEOUT: 3 })); };
    geo.getCurrentPosition = function (s, e) { ask('location'); fail(e); };
    geo.watchPosition = function (s, e) { ask('location'); fail(e); return 0; };
  }
  const cb = navigator.clipboard;
  if (cb) {
    if (cb.read) cb.read = function () { ask('clipboard'); return Promise.reject(no()); };
    if (cb.readText) cb.readText = function () { ask('clipboard'); return Promise.reject(no()); };
  }
  if (navigator.requestMIDIAccess) navigator.requestMIDIAccess = function () { ask('midi'); return Promise.reject(no()); };
  if (document.requestStorageAccess) document.requestStorageAccess = function () { ask('storage access'); return Promise.reject(no()); };
})()`;

// A site's step, as tandem's runner takes it: click the download link and read the
// saved file, or put the upload file in the file input. Downloads go to a temp folder.
async function step(browser, s, site, downloads) {
  if (site.step === 'download') {
    await browser.send('Browser.setDownloadBehavior', { behavior: 'allowAndName', downloadPath: downloads, eventsEnabled: true });
    let done;
    const finished = new Promise((r) => { done = r; });
    browser.on((m) => {
      if (m.method === 'Browser.downloadProgress' && (m.params.state === 'completed' || m.params.state === 'canceled')) done(m.params);
    });
    await s.send('Runtime.evaluate', { expression: "document.getElementById('file').click()", userGesture: true });
    const p = await timeout(finished, 10000, 'the download').catch((e) => ({ state: e.message }));
    if (p.state !== 'completed') return { ok: false, detail: `download ${p.state}` };
    const text = readFileSync(join(downloads, p.guid), 'utf8');
    return { ok: text.includes(site.want), detail: text.slice(0, 40) };
  }
  if (site.step === 'upload') {
    const root = (await s.send('DOM.getDocument')).result.root.nodeId;
    const node = (await s.send('DOM.querySelector', { nodeId: root, selector: 'input[type=file]' })).result?.nodeId;
    if (!node) return { ok: false, detail: 'no file input' };
    const set = await s.send('DOM.setFileInputFiles', { files: [site.upload], nodeId: node });
    return set.error ? { ok: false, detail: set.error.message } : { ok: true, detail: 'file set' };
  }
  return null;
}

// Waits in the page until it is ready to read, by `ready.js`, the rule tandem's runner
// waits by too. At most `max` ms, and a page that cannot answer is read anyway.
const READY = readFileSync(join(here, 'ready.js'), 'utf8').trim().replace(/;$/, '');
async function ready(s, expect, max) {
  await timeout(s.send('Runtime.evaluate', {
    expression: `(${READY})(${JSON.stringify(expect)}, ${max})`, awaitPromise: true, returnByValue: true,
  }), max + 5000, 'ready').catch(() => null);
}

// A site's journey, as tandem's runner takes it: each step runs journey.js in the page,
// then the page settles after a click or key press. Stops at the first failed step.
async function journey(s, site, settle) {
  const code = readFileSync(join(here, 'journey.js'), 'utf8').trim().replace(/;$/, '');
  const where = async () => (await s.send('Runtime.evaluate', { expression: 'location.href', returnByValue: true })).result?.result?.value ?? null;
  const done = [];
  for (const action of site.journey) {
    const before = await where();
    const r = await timeout(s.send('Runtime.evaluate', {
      expression: `(${code})(${JSON.stringify(action)})`, awaitPromise: true, returnByValue: true, userGesture: true,
    }), 20000, 'journey step').catch((e) => ({ result: { exceptionDetails: { text: e.message } } }));
    const check = r.result?.exceptionDetails
      ? { ok: false, detail: clip(r.result.exceptionDetails.exception?.description || r.result.exceptionDetails.text) }
      : { ok: !!r.result?.result?.value?.ok, detail: String(r.result?.result?.value?.detail ?? 'no answer') };
    if (action.click || action.press) await ready(s, [], settle);
    if (action.navigates && check.ok) {
      let after = null;
      for (let i = 0; i < 5 && after === null; i++) { after = await where().catch(() => null); if (after === null) await sleep(1000); }
      if (after === before) { check.ok = false; check.detail += ', and the address stayed the same'; }
    }
    done.push(check);
    if (!check.ok) break;
  }
  return done;
}

async function visit(browser, port, site, probe, settle, downloads) {
  const obs = {
    site: site.name, mode: 'chrome', nav_error: null, load_ms: 0, probe: null, probe_error: null,
    snapshot_lines: null, console: [], blocked: [], crashed: false, hung: false, asks: [],
  };
  let s;
  try { s = await session(browser, port); } catch (e) { obs.probe_error = clip(e.message); return obs; }
  const add = (source, text) => {
    const e = { origin: 'site', source: source || '', text: clip(text) };
    if (obs.console.length < 40 && !obs.console.some((c) => c.source === e.source && c.text === e.text)) obs.console.push(e);
  };
  let loaded;
  const load = new Promise((r) => { loaded = r; });
  s.on((m) => {
    if (m.method === 'Page.loadEventFired') loaded();
    if (m.method === 'Inspector.targetCrashed') { obs.crashed = true; loaded(); }
    if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'debug') {
      const text = String(m.params.args[0]?.value ?? '');
      if (text.startsWith(ASK) && !obs.asks.includes(text.slice(ASK.length))) obs.asks.push(text.slice(ASK.length));
    }
    if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') {
      const text = m.params.args.map((a) => a.value ?? a.description ?? '').join(' ');
      add(m.params.stackTrace?.callFrames?.[0]?.url, text);
    }
    if (m.method === 'Runtime.exceptionThrown') {
      const d = m.params.exceptionDetails;
      add(d.url || d.stackTrace?.callFrames?.[0]?.url, d.exception?.description || d.text);
    }
    if (m.method === 'Log.entryAdded' && m.params.entry.level === 'error') add(m.params.entry.url, m.params.entry.text);
  });
  try {
    await Promise.all(['Page.enable', 'Runtime.enable', 'Log.enable', 'Inspector.enable'].map((m) => s.send(m)));
    await s.send('Emulation.setFocusEmulationEnabled', { enabled: true });
    await s.send('Page.addScriptToEvaluateOnNewDocument', { source: RECORDER });
    const started = Date.now();
    const nav = await timeout(s.send('Page.navigate', { url: site.url }), 30000, 'navigation');
    if (nav.result?.errorText) obs.nav_error = nav.result.errorText;
    await timeout(load, 30000, 'load').catch((e) => { obs.nav_error = obs.nav_error || e.message; });
    obs.load_ms = Date.now() - started;
    await ready(s, site.expect, settle);
    if (site.step) obs.step = await step(browser, s, site, downloads).catch((e) => ({ ok: false, detail: clip(e.message) }));
    if (site.journey && site.journey.length) obs.journey = await journey(s, site, settle);
    const expression = `(${probe})(${JSON.stringify(site.expect)}, ${JSON.stringify({ media: site.media ?? null })})`;
    const r = await timeout(s.send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true, userGesture: true }), 15000, 'probe');
    if (r.result?.exceptionDetails) obs.probe_error = clip(r.result.exceptionDetails.exception?.description || 'the probe threw');
    else obs.probe = r.result?.result?.value ?? null;
  } catch (e) {
    obs.probe_error = clip(e.message);
  }
  await s.close();
  return obs;
}

async function main() {
  const args = parseArgs(process.argv.slice(2));
  const sites = JSON.parse(readFileSync(args.sites, 'utf8'));
  const probe = readFileSync(join(here, 'probe.js'), 'utf8').trim().replace(/;$/, '');
  const dir = mkdtempSync(join(tmpdir(), 'tandem-sites-chrome-'));
  let chrome = null;
  let browser = null;
  const out = [];
  try {
    chrome = await launch(args.chrome, dir);
    browser = await connect(chrome.browserWs);
    await offscreen(browser);
    for (const [i, site] of sites.entries()) {
      const obs = await visit(browser, chrome.port, site, probe, args.settle, join(dir, 'downloads'));
      out.push(obs);
      process.stderr.write(`chrome ${i + 1}/${sites.length} ${site.name} ${obs.load_ms} ms${obs.probe ? '' : ' (not read)'}\n`);
    }
  } finally {
    if (browser) browser.close();
    await stop(chrome && chrome.pid);
    rmSync(dir, { recursive: true, force: true });
  }
  writeFileSync(args.out, JSON.stringify(out));
}

main().catch((e) => { process.stderr.write(`${e.stack || e}\n`); process.exit(1); });
