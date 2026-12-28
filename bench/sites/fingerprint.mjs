// How automated each browser looks to a page: tandem's human and agent tabs, a
// person's Chrome, and the agent tools agentbench compares, each on the same public
// bot detection pages and on a probe page of our own.
//
//   node bench/sites/fingerprint.mjs --app target/bundle/tandem-shell.app --out DIR
//        [--only chrome,tandem-human,tandem-agent,playwright,chrome-devtools,browser-use]
//        [--pages creepjs,sannysoft,probe] [--quick] [--wait MS] [--headed]
//
// Writes DIR/<time>.json and DIR/<time>.md. `just fingerprint` runs it. Needs Node 22,
// npx and uvx, and the network. --quick reads only the probe page, served on
// 127.0.0.1, so it visits no public page and takes seconds.
//
// Every setup, and every page within it, runs at once, each page in a browser of its
// own, so one page never shares a window or a tab strip with another. The one order
// kept: agent tabs open once the tools' browsers are up (see main). A page is read
// as soon as it says it has finished (`ready` in fingerprint-read.js) and the reading
// holds, instead of after a fixed wait. Chrome and the tandem human tab must not see
// DevTools while a page loads, so their first read waits for the time a page takes
// to finish in the other setups (QUIET_FIRST_READ). --wait caps the wait for a page.
//
// Every browser runs in the background. tandem and Chrome launch through Launch
// Services without activating (`open -g -j`) on temp profiles and quit with SIGTERM.
// The agent tools run as agentbench runs them (`bench/runner/src/run/harness.rs`):
// headless, on a fresh profile, at the same pinned versions. Each tool opens the page
// with its own navigate tool and reads it with its own evaluate tool, which
// is what an agent told "open this page and report what it says" would do. No model
// runs, so the comparison is free and repeatable. See docs/site-compat.md.
//
// --headed runs each tool in its own default instead, a visible browser window, as
// Playwright MCP, Chrome DevTools MCP and browser-use start when a display exists. Those
// windows come to the front, so only the human runs it, when they are away from the Mac.
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connectMcp } from './mcp-client.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const POLL = 250;
// When Chrome and the tandem human tab first read each page. The longest a page took
// to say it was ready in the setups that read it as it loads, with room to spare: the
// probe finishes 4.2 s after its last check, sannysoft waits on a broken image from
// another site, and CreepJS draws its scores after a few seconds of checks. A page that
// is not ready by then is read again until it is, and its `reads` in the JSON says so.
const QUIET = new Set(['chrome', 'tandem-human']);
// npx checks the registry for a pinned version it already has. Skip that: the pin is
// exact, so the package is the same, and a run needs no network for the probe alone.
const NPX_ENV = { npm_config_prefer_offline: 'true' };
const QUIET_FIRST_READ = { probe: 5500, sannysoft: 8000, creepjs: 8000 };

// The pinned versions agentbench runs. Keep in step with harness.rs.
const PLAYWRIGHT_MCP = '@playwright/mcp@0.0.88';
const CHROME_DEVTOOLS_MCP = 'chrome-devtools-mcp@1.17.0';
const BROWSER_USE = 'browser-use[cli]==1.0.12';
const BROWSER_USE_LAUNCH = "import sys; from browser_use.cli import _run_mcp_stdio_server as run; run('browser_use.mcp.cli_mcp', own_browser=True, headless=True, user_data_dir=sys.argv[1])";
const CHROME_APP = '/Applications/Google Chrome.app';

const PAGES = {
  creepjs: 'https://abrahamjuliot.github.io/creepjs/',
  sannysoft: 'https://bot.sannysoft.com/',
  probe: null, // served on 127.0.0.1 below
};
const SETUPS = ['chrome', 'tandem-human', 'tandem-agent', 'playwright', 'chrome-devtools', 'browser-use'];

// The reader returns its JSON wrapped in a marker, base64, so every tool's way of
// printing a returned string still gives it back intact.
const READER = readFileSync(join(here, 'fingerprint-read.js'), 'utf8').trim();
const WRAPPED = `() => { const s = (${READER})(); return 'FP:' + btoa(unescape(encodeURIComponent(s))) + ':FP'; }`;
export function unwrap(text) {
  const m = /FP:([A-Za-z0-9+/=]+):FP/.exec(text || '');
  if (!m) throw new Error(`no reading in: ${String(text).slice(0, 400)}`);
  return JSON.parse(Buffer.from(m[1], 'base64').toString('utf8'));
}

function parseArgs(argv) {
  const out = { wait: 30000, only: SETUPS, pages: Object.keys(PAGES), out: 'target/fingerprint', headed: false };
  for (let i = 0; i < argv.length; i += 2) {
    const key = argv[i].replace(/^--/, '');
    if (key === 'headed' || key === 'quick') { out[key] = true; i -= 1; continue; }
    const value = argv[i + 1];
    if (key === 'wait') out.wait = Number(value);
    else if (key === 'only' || key === 'pages') out[key] = value.split(',');
    else out[key] = value;
  }
  if (out.quick) out.pages = ['probe'];
  if (!out.app && out.only.some((s) => s.startsWith('tandem'))) throw new Error('--app is required for tandem');
  return out;
}

function serveProbe() {
  const page = readFileSync(join(here, 'fingerprint-probe.html'));
  const server = createServer((req, res) => {
    res.writeHead(200, { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-store' });
    res.end(page);
  });
  return new Promise((r) => server.listen(0, '127.0.0.1', () => r(server)));
}

async function stop(pid) {
  if (!pid) return;
  try { process.kill(pid, 'SIGTERM'); } catch (e) { return; }
  for (let i = 0; i < 80; i++) {
    try { process.kill(pid, 0); } catch (e) { return; }
    await sleep(250);
  }
  try { process.kill(pid, 'SIGKILL'); } catch (e) { /* gone */ }
}

// Reads a page until it is ready and two readings in a row agree, then returns the
// last. `read` runs the reader once and may throw while the page is still loading.
// `first` is when to start, from now. Gives up `wait` ms after the first read, with
// the last reading marked not ready. Each reading carries how many reads it took and
// when, in ms from the start, the one kept was taken.
async function readWhenReady(read, { first = 0, wait }) {
  const start = Date.now();
  await sleep(first);
  const until = Date.now() + wait;
  let reads = 0; let last; let lastKey; let error;
  for (;;) {
    try {
      const r = unwrap(await read());
      reads += 1;
      const key = JSON.stringify(r);
      if (r.ready && key === lastKey) return { ...r, reads, ms: Date.now() - start };
      last = r; lastKey = key; error = undefined;
    } catch (e) { error = e; }
    if (Date.now() > until) {
      if (last) return { ...last, reads, ms: Date.now() - start, ready: false };
      throw error || new Error('no reading');
    }
    await sleep(POLL);
  }
}

// One DevTools connection, to the browser or a page.
async function cdp(url) {
  const ws = new WebSocket(url);
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = () => j(new Error('DevTools connection failed')); });
  let id = 0;
  const waiting = new Map();
  ws.onmessage = (e) => {
    const m = JSON.parse(e.data);
    if (waiting.has(m.id)) { waiting.get(m.id)(m); waiting.delete(m.id); }
  };
  return {
    send: (method, params = {}) => new Promise((r) => { const n = ++id; waiting.set(n, r); ws.send(JSON.stringify({ id: n, method, params })); }),
    close: () => ws.close(),
  };
}

// Runs fn over each page at once and gathers the results by page name.
async function eachPage(pages, fn) {
  const out = {};
  await Promise.all(pages.map(async ([name, url]) => {
    try { out[name] = await fn(name, url); } catch (e) { out[name] = { error: String(e.message || e) }; }
  }));
  return Object.fromEntries(pages.map(([name]) => [name, out[name]]));
}

// A person's Chrome: stock, hidden and off screen, the same switches as the site
// suite's baseline, one Chrome per page. The page opens in a new background window,
// off screen at the site suite's size, that no DevTools client attaches to until it has had time to load and settle, so the page runs as it
// would for a person. The reader then runs through Runtime.evaluate, without the
// Runtime domain on.
async function chromePage(name, url, wait) {
  const dir = mkdtempSync('/tmp/fp-chrome-');
  const args = [
    `--user-data-dir=${dir}`, '--remote-debugging-port=0', '--no-first-run',
    '--no-default-browser-check', '--mute-audio', '--window-size=1280,820',
    '--window-position=-32000,-32000', '--disable-backgrounding-occluded-windows',
    '--disable-renderer-backgrounding', '--disable-background-timer-throttling',
    // Chrome makes itself the active app when it opens its first window, even when
    // launched with `open -g`, which takes the human's focus. With no startup window,
    // and the page's window opened in the background, it never does.
    '--disable-blink-features=AutomationControlled', '--no-startup-window',
  ];
  execFileSync('open', ['-g', '-j', '-n', '-a', CHROME_APP, '--args', ...args]);
  let port; let pid;
  try {
    for (let i = 0; i < 400 && !pid; i++) {
      try {
        port = Number(readFileSync(join(dir, 'DevToolsActivePort'), 'utf8').split('\n')[0]);
        const main = `^${CHROME_APP.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}/Contents/MacOS/[^/]+ .*--user-data-dir=${dir}( |$)`;
        pid = Number(spawnSync('pgrep', ['-f', main]).stdout.toString().trim().split('\n')[0]) || undefined;
      } catch (e) { /* not yet */ }
      if (!pid) await sleep(50);
    }
    if (!pid) throw new Error('Chrome did not open its DevTools port');
    const version = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json();
    const browser = await cdp(version.webSocketDebuggerUrl);
    try {
      const made = await browser.send('Target.createTarget', {
        url, newWindow: true, background: true, left: -32000, top: -32000, width: 1280, height: 820,
      });
      const targetId = made.result.targetId;
      const reading = await readWhenReady(async () => {
        const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
        const page = await cdp(list.find((t) => t.id === targetId).webSocketDebuggerUrl);
        try {
          const r = await page.send('Runtime.evaluate', { expression: `(${WRAPPED})()`, returnByValue: true, awaitPromise: true });
          return r.result?.result?.value;
        } finally { page.close(); }
      }, { first: QUIET_FIRST_READ[name], wait });
      return { version: version.Browser, reading };
    } finally { browser.close(); }
  } finally {
    await stop(pid);
    rmSync(dir, { recursive: true, force: true });
  }
}

async function chrome(pages, wait) {
  const got = await eachPage(pages, (name, url) => chromePage(name, url, wait));
  const version = Object.values(got).find((g) => g.version)?.version;
  return { version, pages: Object.fromEntries(Object.entries(got).map(([k, g]) => [k, g.reading || g])) };
}

// tandem, launched as the site suite launches it: hidden, on a temp profile, socket
// and cache, with blocking on as it ships. Quit with SIGTERM.
// `settled` waits for the app to log that its window is open.
async function launchTandem(app, urls, { settled = false } = {}) {
  const dir = mkdtempSync('/tmp/fp-tandem-');
  const shell = join(app, 'Contents/MacOS/tandem-shell');
  const socket = join(dir, 'tandem.sock');
  const env = {
    TANDEM_PROFILE: join(dir, 'profile'), TANDEM_SOCKET: socket, TANDEM_CEF_CACHE: join(dir, 'cef'),
    TANDEM_LAUNCH_BACKGROUND: '1', TANDEM_TELEMETRY: 'off', TANDEM_APPROVALS: '0', NO_COLOR: '1', RUST_LOG: 'info',
  };
  mkdirSync(env.TANDEM_PROFILE, { recursive: true });
  const log = join(dir, 'app.log');
  const openArgs = ['-g', '-j', '-n', '-a', app, '--stdout', log, '--stderr', log];
  for (const [k, v] of Object.entries(env)) openArgs.push('--env', `${k}=${v}`);
  execFileSync('open', [...openArgs, '--args', ...urls]);
  // Several run at once, so find this one by its profile.
  const mine = `^${shell.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}( |$)`;
  let pid;
  for (let i = 0; i < 600; i++) {
    if (!pid) {
      for (const found of spawnSync('pgrep', ['-f', mine]).stdout.toString().trim().split('\n').filter(Boolean)) {
        const environ = spawnSync('ps', ['eww', '-o', 'command=', '-p', found]).stdout.toString();
        if (environ.includes(`TANDEM_PROFILE=${env.TANDEM_PROFILE}`)) pid = Number(found);
      }
    }
    const up = !settled || (existsSync(log) && readFileSync(log, 'utf8').includes('browser window open'));
    if (pid && up && existsSync(socket)) {
      try {
        const client = await connectMcp(join(app, 'Contents/MacOS/tandem-mcp'), ['--no-launch'], { TANDEM_SOCKET: socket });
        return { pid, dir, client, app, socket };
      } catch (e) { /* not answering yet */ }
    }
    await sleep(100);
  }
  // Leave nothing running. The log goes with the temp folder, so keep its end.
  const tail = existsSync(log) ? readFileSync(log, 'utf8').slice(-1500) : '';
  await stop(pid);
  rmSync(dir, { recursive: true, force: true });
  throw new Error(`tandem did not start: ${tail}`);
}

async function quitTandem(t) {
  await t.client.close().catch(() => {});
  await stop(t.pid);
  rmSync(t.dir, { recursive: true, force: true });
}

// The tab id a script returned between markers, however execute prints it.
const tabOf = (text) => {
  const m = /TAB:(.+?):TAB/.exec(text || '');
  if (!m) throw new Error(`no tab in: ${String(text).slice(0, 400)}`);
  return m[1];
};

const tandemRun = async (client, code, params = {}) => {
  const text = await client.call('execute', { code, params }, 120000);
  return text;
};

// The app's version and the commit it was built from, which a dev build needs.
function appVersion(app) {
  let version = 'unknown';
  try {
    version = execFileSync('/usr/libexec/PlistBuddy', ['-c', 'Print CFBundleShortVersionString', join(app, 'Contents/Info.plist')]).toString().trim();
  } catch (e) { /* no plist */ }
  const commit = spawnSync('git', ['rev-parse', '--short', 'HEAD'], { cwd: here }).stdout?.toString().trim();
  return commit ? `${version} (${commit})` : version;
}

// A human's tab: the page opens from the command line, as a link opened from another
// app does, with no DevTools on it while it loads. One app per page, so each page is
// its window's only tab. After it settles, the agent takes the tab and reads it, so
// the reading is the only thing DevTools does to it.
async function tandemHuman(app, pages, wait) {
  const got = await eachPage(pages, async (name, url) => {
    const t = await launchTandem(app, [url]);
    try {
      let tab;
      return await readWhenReady(async () => {
        if (!tab) {
          tab = tabOf(await tandemRun(t.client, `
            const tabs = tandem.listHumanTabs();
            const tab = tabs.find((t) => t.active) || tabs[0];
            if (!tab) throw new Error('no human tab');
            tandem.takeTab(tab.id);
            return 'TAB:' + tab.id + ':TAB';`));
        }
        return tandemRun(t.client, 'return tandem.evaluate(params.tab, ' + WRAPPED + ');', { tab });
      }, { first: QUIET_FIRST_READ[name], wait });
    } finally { await quitTandem(t); }
  });
  return { version: appVersion(app), pages: got };
}

// An agent tab: opened and loaded by the agent through `execute`, so DevTools is on
// it from before the page loads, as it is for every agent task. One app per page, as
// for the human tab. Agent tabs opened together in one app can take a 1024 by 768
// view instead of the window's, and one opened before the app's window is up can read
// a screen with no menu bar, so the agent starts once the window is open, and once
// the tools' browsers have launched, which can do the same.
async function tandemAgent(app, pages, wait, toolsUp) {
  const got = await eachPage(pages, async (name, url) => {
    const t = await launchTandem(app, [], { settled: true });
    try {
      await toolsUp;
      const tab = tabOf(await tandemRun(t.client, "const tab = tandem.openTab(); tandem.navigate(tab, params.url); return 'TAB:' + tab + ':TAB';", { url }));
      return await readWhenReady(() => tandemRun(t.client, 'return tandem.evaluate(params.tab, ' + WRAPPED + ');', { tab }), { wait });
    } finally { await quitTandem(t); }
  });
  return { version: appVersion(app), pages: got };
}

// The agent tools, each as agentbench configures it in harness.rs.
const TOOLS = {
  playwright: {
    version: PLAYWRIGHT_MCP,
    server: (scratch, headed) => ['npx', ['-y', PLAYWRIGHT_MCP, ...(headed ? [] : ['--headless']), '--isolated', '--output-dir', scratch]],
    open: (c, url) => c.call('browser_navigate', { url }),
    read: (c) => c.call('browser_evaluate', { function: WRAPPED }),
  },
  'chrome-devtools': {
    version: CHROME_DEVTOOLS_MCP,
    server: (scratch, headed) => ['npx', ['-y', CHROME_DEVTOOLS_MCP, ...(headed ? [] : ['--headless']), '--isolated', '--workspace', scratch, '--no-usage-statistics', '--no-performance-crux']],
    // Its first page, the one it starts with, is page 1.
    open: (c, url) => c.call('navigate_page', { pageId: 1, type: 'url', url }),
    read: (c) => c.call('evaluate_script', { pageId: 1, function: WRAPPED }),
  },
  'browser-use': {
    version: BROWSER_USE,
    server: (scratch, headed) => ['uvx', ['--from', BROWSER_USE, 'python', '-c', headed ? BROWSER_USE_LAUNCH.replace('headless=True', 'headless=False') : BROWSER_USE_LAUNCH, join(scratch, 'profile')],
      { ANONYMIZED_TELEMETRY: 'false', BROWSER_USE_NO_UPDATE_CHECK: '1', BROWSER_USE_AUTO_LOGIN: 'false' }],
    open: (c, url) => c.call('browser_exec', { code: `goto_url(${JSON.stringify(url)})` }),
    read: (c) => c.call('browser_exec', { code: `print(js(${JSON.stringify(`(${WRAPPED})()`)}))` }),
  },
};

// One server per page, all at once, each on its own fresh profile, as agentbench
// starts one per task.
// `opened` is called once the page has opened, or failed to.
async function tool(name, pages, wait, headed, opened) {
  const spec = TOOLS[name];
  const got = await eachPage(pages, async (page, url) => {
    const scratch = mkdtempSync('/tmp/fp-tool-');
    const [cmd, args, env] = spec.server(scratch, headed);
    let marked = false;
    const mark = () => { if (!marked) { marked = true; opened(); } };
    try {
      const c = await connectMcp(cmd, args, { ...NPX_ENV, ...(env || {}) });
      try {
        await spec.open(c, url).finally(mark);
        return await readWhenReady(() => spec.read(c), { wait });
      } finally { await c.close(); }
    } finally {
      mark();
      rmSync(scratch, { recursive: true, force: true });
    }
  });
  return { version: `${spec.version}${headed ? ', headed' : ', headless'}`, pages: got };
}

// ---- Judging -----------------------------------------------------------------

// What the probe saw that a person's browser would not show.
export function probeFlags(p) {
  if (!p) return ['no reading'];
  const flags = [];
  if (p.webdriver) flags.push('navigator.webdriver true');
  if (/Headless/i.test(p.userAgent)) flags.push('HeadlessChrome in the user agent');
  if (/Headless/i.test(p.workerUserAgent || '')) flags.push('HeadlessChrome in a worker\'s user agent');
  if ((p.brands || []).some((b) => /Headless/i.test(b))) flags.push('HeadlessChrome in client hints');
  if (p.runtimeLeak) flags.push('DevTools Runtime domain on (console reads an error\'s stack)');
  if (!p.plugins || p.plugins.length === 0) flags.push('no plugins');
  if (p.outer && p.inner && p.outer[0] === 0) flags.push('outer window size 0');
  if (/SwiftShader/i.test(p.webglRenderer || '')) flags.push('SwiftShader WebGL renderer');
  if (p.notification === 'denied' && p.notificationQuery === 'prompt') flags.push('Notification.permission denied while permissions say prompt');
  if (!p.hasFocus) flags.push('document.hasFocus() false');
  if (p.visibility !== 'visible') flags.push(`visibilityState ${p.visibility}`);
  if (!p.chromeKeys || !p.chromeKeys.length) flags.push('no window.chrome');
  if (p.intlLocale && p.languages && p.languages[0] && p.intlLocale !== p.languages[0]) flags.push(`Intl locale ${p.intlLocale} against language ${p.languages[0]}`);
  if (!p.taskbar) flags.push('screen with no taskbar or menu bar (avail size equals size)');
  return flags;
}

export function sannyFails(rows) {
  return (rows || []).filter((r) => r.result !== 'passed').map((r) => `${r.test} (${r.result}: ${r.value})`);
}

function summary(results, date) {
  const lines = [`# Fingerprint comparison, ${date}`, ''];
  lines.push('| Setup | Version | Engine |', '|---|---|---|');
  for (const [name, r] of Object.entries(results)) {
    // The engine's own version, as the page reads it.
    const engine = r.pages?.probe?.probe?.fullVersionList?.find((b) => /Chromium/.test(b)) || '';
    lines.push(`| ${name} | ${r.version || r.error || ''} | ${engine} |`);
  }
  lines.push('');
  lines.push('## CreepJS scores', '', '| Setup | headless | like headless | stealth |', '|---|---:|---:|---:|');
  for (const [name, r] of Object.entries(results)) {
    const c = r.pages?.creepjs?.creep;
    const cell = (k) => (c?.[k] ? `${c[k].score}%${c[k].hits.length ? ` (${c[k].hits.join(', ')})` : ''}` : (r.pages?.creepjs?.error || r.error || 'no reading'));
    lines.push(`| ${name} | ${cell('headless')} | ${cell('like headless')} | ${cell('stealth')} |`);
  }
  lines.push('', '## bot.sannysoft.com, tests not passed', '');
  for (const [name, r] of Object.entries(results)) {
    const p = r.pages?.sannysoft;
    const fails = p && !p.error ? sannyFails(p.rows) : [p?.error || 'no reading'];
    lines.push(`- **${name}**: ${fails.length ? fails.join('; ') : 'none'}`);
  }
  lines.push('', '## Probe page flags', '');
  for (const [name, r] of Object.entries(results)) {
    const p = r.pages?.probe;
    const flags = p && !p.error ? probeFlags(p.probe) : [p?.error || 'no reading'];
    lines.push(`- **${name}**: ${flags.length ? flags.join('; ') : 'none'}`);
  }
  lines.push('', '## Probe page values', '');
  const keys = ['userAgent', 'brands', 'fullVersionList', 'webdriver', 'runtimeLeak', 'plugins', 'languages', 'intlLocale', 'outer', 'inner', 'screen', 'hasFocus', 'visibility', 'notification', 'notificationQuery', 'webglRenderer', 'chromeKeys', 'codecs', 'pdfViewerEnabled', 'deviceMemory', 'hardwareConcurrency'];
  const names = Object.keys(results);
  lines.push(`| Signal | ${names.join(' | ')} |`, `|---|${names.map(() => '---').join('|')}|`);
  for (const k of keys) {
    const cell = (n) => { const v = results[n].pages?.probe?.probe?.[k]; return v === undefined ? '' : JSON.stringify(v).replace(/\|/g, '/').slice(0, 120); };
    lines.push(`| ${k} | ${names.map(cell).join(' | ')} |`);
  }
  return `${lines.join('\n')}\n`;
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  const server = await serveProbe();
  PAGES.probe = `http://127.0.0.1:${server.address().port}/fingerprint-probe.html`;
  const pages = opts.pages.map((p) => [p, PAGES[p]]);
  const results = {};
  const started = Date.now();
  // A tool's browser launching while an agent tab opens can give the tab a screen with
  // no menu bar, so agent tabs open once the tools' pages have.
  const toolPages = opts.only.filter((s) => TOOLS[s]).length * pages.length;
  let toolsOpened;
  const toolsUp = new Promise((r) => { toolsOpened = r; });
  // Each tool page calls this once its page has opened, or failed to.
  let opened = 0;
  const toolOpened = () => { opened += 1; if (opened >= toolPages) toolsOpened(); };
  if (!toolPages) toolsOpened();
  await Promise.all(opts.only.map(async (setup) => {
    try {
      if (setup === 'chrome') results[setup] = await chrome(pages, opts.wait);
      else if (setup === 'tandem-human') results[setup] = await tandemHuman(resolve(opts.app), pages, opts.wait);
      else if (setup === 'tandem-agent') results[setup] = await tandemAgent(resolve(opts.app), pages, opts.wait, toolsUp);
      else results[setup] = await tool(setup, pages, opts.wait, opts.headed, toolOpened);
    } catch (e) { results[setup] = { error: String(e.message || e) }; }
    process.stderr.write(`${setup} done in ${((Date.now() - started) / 1000).toFixed(1)} s\n`);
  }));
  for (const [name, r] of Object.entries(results)) {
    for (const [page, p] of Object.entries(r.pages || {})) {
      if (p.ready === false) process.stderr.write(`${name} ${page}: not ready after --wait, read anyway\n`);
      else if (QUIET.has(name) && p.reads > 2) process.stderr.write(`${name} ${page}: not ready at the first read, ${p.reads} reads\n`);
    }
  }
  // Setups finish in any order. Report them in the order asked.
  const ordered = Object.fromEntries(opts.only.filter((s) => results[s]).map((s) => [s, results[s]]));
  server.close();
  const date = new Date().toISOString();
  const stamp = date.replace(/[:.]/g, '-').slice(0, 19);
  mkdirSync(opts.out, { recursive: true });
  writeFileSync(join(opts.out, `${stamp}.json`), JSON.stringify({ date, seconds: (Date.now() - started) / 1000, results: ordered }, null, 2));
  const md = summary(ordered, date);
  writeFileSync(join(opts.out, `${stamp}.md`), md);
  process.stdout.write(`${join(opts.out, stamp)}.md\n`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main().catch((e) => { console.error(e); process.exit(1); });
