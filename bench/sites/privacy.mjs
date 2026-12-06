// Public ad block and privacy test pages, read the same way in tandem and in Chrome.
//
//   node bench/sites/privacy.mjs --browser tandem|tandem-off|chrome [--out FILE]
//        [--app PATH] [--chrome APP] [--extension DIR] [--only NAME]... [--webrtc on]
//
// tandem launches like scripts/dev/launch-test.sh: `open -g -j`, TANDEM_LAUNCH_BACKGROUND=1,
// a temp profile, socket and CEF cache, and SIGTERM to quit. It is read over MCP
// `execute` through the app's own bridge, with `tandem.evaluate` and `tandem.snapshot`.
// Chrome launches as bench/sites/chrome.mjs does: hidden, off screen, a temp profile, no
// extensions unless --extension names one (unpacked), and SIGTERM to quit.
//
// Both run the one probe below in the page, after the same wait. Nothing here favours
// tandem: same pages, same order, same waits, same clicks. See docs/privacy-tests.md.
// Needs Node 22 or later and the network.
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync, existsSync } from 'node:fs';
import { createInterface } from 'node:readline';
import { join } from 'node:path';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const timeout = (p, ms, what) => Promise.race([p, sleep(ms).then(() => { throw new Error(`${what} took over ${ms} ms`); })]);

// The pages. `wait` is how long the page gets after it loads, `click` a button to press
// first (matched by its text), and `after` the most to wait after that click, ending
// early once the page's text matches `until`.
const TESTS = [
  // d3ward's own page is archived and runs no tests. turtlecute is its maintained fork.
  { name: 'turtlecute', url: 'https://adblock.turtlecute.org/', wait: 30000, marks: true },
  { name: 'adblock-tester', url: 'https://adblock-tester.com/', wait: 30000 },
  { name: 'canyoublockit-basic', url: 'https://canyoublockit.com/testing/', wait: 10000 },
  { name: 'canyoublockit-extreme', url: 'https://canyoublockit.com/extreme-test/', wait: 10000 },
  { name: 'coveryourtracks', url: 'https://coveryourtracks.eff.org/', wait: 3000, click: '^\\s*test your browser\\s*$', after: 120000, until: 'tracking ads\\?\\s*(yes|no|partial)' },
  // Gathering ICE candidates can make macOS ask for Local Network access, so this one
  // runs only with --webrtc, on a Mac where the app already has it.
  { name: 'browserleaks-webrtc', url: 'https://browserleaks.com/webrtc', wait: 10000, webrtc: true },
  { name: 'browserleaks-canvas', url: 'https://browserleaks.com/canvas', wait: 10000 },
  { name: 'browserleaks-fonts', url: 'https://browserleaks.com/fonts', wait: 20000 },
];

// Runs in the page, in both browsers. Reads text, ad shaped boxes, frames and what the
// page can learn about the browser. IP addresses are never kept, only their kind.
const PROBE = String(async (opts) => {
  const vis = (el) => {
    const r = el.getBoundingClientRect();
    const s = getComputedStyle(el);
    return r.width > 1 && r.height > 1 && s.display !== 'none' && s.visibility !== 'hidden' && Number(s.opacity) > 0;
  };
  const sizes = [[728, 90], [300, 250], [160, 600], [320, 50], [300, 600], [970, 250], [970, 90], [468, 60], [336, 280], [320, 100], [250, 250]];
  const adSized = [...document.querySelectorAll('iframe, ins, div, img, a')].filter((el) => {
    const r = el.getBoundingClientRect();
    return sizes.some(([w, h]) => Math.abs(r.width - w) <= 2 && Math.abs(r.height - h) <= 2) && vis(el);
  }).length;
  const frames = [...document.querySelectorAll('iframe')].filter(vis).map((f) => {
    try { return new URL(f.src, location.href).host || 'about:blank'; } catch (e) { return 'bad src'; }
  });
  const ins = [...document.querySelectorAll('ins.adsbygoogle, [id^="google_ads"], [data-ad-slot], [id*="div-gpt"]')].filter(vis).length;
  const nav = navigator;
  const fp = {
    userAgent: nav.userAgent,
    brands: (nav.userAgentData && nav.userAgentData.brands || []).map((b) => `${b.brand} ${b.version}`),
    languages: nav.languages,
    hardwareConcurrency: nav.hardwareConcurrency,
    deviceMemory: nav.deviceMemory ?? null,
    plugins: nav.plugins.length,
    webdriver: nav.webdriver,
    doNotTrack: nav.doNotTrack,
    globalPrivacyControl: nav.globalPrivacyControl ?? null,
    screen: `${screen.width}x${screen.height}x${screen.colorDepth}@${devicePixelRatio}`,
    timezone: Intl.DateTimeFormat().resolvedOptions().timeZone,
    visibility: document.visibilityState,
  };
  let webrtc = null;
  if (opts.webrtc) {
    webrtc = { host: 0, hostMdns: 0, hostRawIp: 0, srflx: 0, relay: 0, error: null };
    try {
      const pc = new RTCPeerConnection({ iceServers: [{ urls: 'stun:stun.l.google.com:19302' }] });
      pc.createDataChannel('x');
      const done = new Promise((ok) => {
        pc.onicecandidate = (e) => {
          if (!e.candidate) return ok();
          const c = e.candidate.candidate.split(' ');
          const addr = c[4] || '';
          const type = c[7];
          if (type === 'host') {
            webrtc.host += 1;
            if (addr.endsWith('.local')) webrtc.hostMdns += 1; else webrtc.hostRawIp += 1;
          } else if (type === 'srflx') webrtc.srflx += 1;
          else if (type === 'relay') webrtc.relay += 1;
        };
        setTimeout(ok, 6000);
      });
      await pc.setLocalDescription(await pc.createOffer());
      await done;
      pc.close();
    } catch (e) { webrtc.error = String(e && e.message || e); }
  }
  // Drops anything that looks like an IP address, so none reaches a file.
  const text = (document.body ? document.body.innerText : '')
    .replace(/\b\d{1,3}(\.\d{1,3}){3}\b/g, '<ip>')
    .replace(/\b[0-9a-f]{1,4}(:[0-9a-f]{0,4}){3,7}\b/gi, '<ip>')
    .slice(0, 12000);
  // Each test row's own text and classes, for pages that mark a pass or fail by class.
  const marks = opts.marks ? [...document.querySelectorAll('li, tr, div')]
    .filter((el) => el.children.length <= 3 && /^[a-z0-9.-]+\.[a-z]{2,}$/i.test((el.innerText || '').trim()))
    .map((el) => ({ text: el.innerText.trim(), cls: `${el.className} / ${el.parentElement && el.parentElement.className}`, color: getComputedStyle(el).color, bg: getComputedStyle(el).backgroundColor }))
    .slice(0, 300) : null;
  return { url: location.href, title: document.title, adSized, frames, ins, fp, webrtc, marks, text };
});

// Presses the first button or link whose text matches.
const CLICK = String((pattern) => {
  const re = new RegExp(pattern, 'i');
  const el = [...document.querySelectorAll('button, a, input[type=submit]')].find((e) => re.test(e.innerText || e.value || ''));
  if (!el) return false;
  el.click();
  return true;
});

function parseArgs(argv) {
  const out = { chrome: '/Applications/Google Chrome.app', app: 'target/bundle/tandem-shell.app', only: [] };
  for (let i = 0; i < argv.length; i += 2) {
    const key = argv[i].replace(/^--/, '');
    if (key === 'only') out.only.push(argv[i + 1]); else out[key] = argv[i + 1];
  }
  if (!out.browser) throw new Error('usage: privacy.mjs --browser tandem|tandem-off|chrome');
  out.out = out.out || `target/privacy/${out.browser}${out.extension ? '-ext' : ''}.json`;
  return out;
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

// tandem, over its MCP bridge.
async function tandem(args, blocking) {
  const app = execFileSync('sh', ['-c', `cd "${args.app}" && pwd`]).toString().trim();
  const dir = mkdtempSync('/tmp/tandem-privacy.');
  const env = {
    TANDEM_PROFILE: `${dir}/profile`, TANDEM_SOCKET: `${dir}/tandem.sock`, TANDEM_CEF_CACHE: `${dir}/cef`,
    TANDEM_LAUNCH_BACKGROUND: '1', TANDEM_TELEMETRY: 'off', TANDEM_APPROVALS: '0', NO_COLOR: '1',
    RUST_LOG: 'info,tandem::adblock=trace',
  };
  execFileSync('mkdir', ['-p', env.TANDEM_PROFILE]);
  writeFileSync(`${env.TANDEM_PROFILE}/settings.json`, JSON.stringify({ blocking: { ads_and_trackers: blocking } }));
  const log = `${dir}/app.log`;
  const open = ['-g', '-j', '-n', '-a', app, '--stdout', log, '--stderr', log];
  for (const [k, v] of Object.entries(env)) open.push('--env', `${k}=${v}`);
  execFileSync('open', open);
  const shell = `${app}/Contents/MacOS/tandem-shell`;
  let pid = 0;
  for (let i = 0; i < 120 && !existsSync(env.TANDEM_SOCKET); i++) await sleep(250);
  pid = Number(spawnSync('pgrep', ['-n', '-f', `^${shell}( |$)`]).stdout.toString().trim());
  if (!existsSync(env.TANDEM_SOCKET)) throw new Error('tandem opened no socket');
  // The blocker loads on a background thread after the first window. Give it time, so
  // the first page is not let through before it is ready.
  await sleep(5000);
  const bridge = spawn(`${app}/Contents/MacOS/tandem-mcp`, ['--no-launch'], { env: { ...process.env, TANDEM_SOCKET: env.TANDEM_SOCKET }, stdio: ['pipe', 'pipe', 'ignore'] });
  const lines = createInterface({ input: bridge.stdout });
  const pending = new Map();
  lines.on('line', (l) => { try { const m = JSON.parse(l); if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); } } catch (e) { /* not ours */ } });
  let id = 0;
  const request = (method, params) => new Promise((r) => { id += 1; pending.set(id, r); bridge.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', id, method, params })}\n`); });
  await request('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'privacy-tests', version: '0' } });
  bridge.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' })}\n`);
  const execute = async (code, params) => {
    const m = await timeout(request('tools/call', { name: 'execute', arguments: { code, params } }), 120000, 'execute');
    const text = (m.result?.content || []).filter((c) => c.type === 'text').map((c) => c.text).join('\n');
    if (m.error || m.result?.isError) throw new Error(`execute: ${m.error?.message || text}`.slice(0, 400));
    let v;
    try { v = JSON.parse(text); } catch (e) { throw new Error(`execute said: ${text.slice(0, 300)}`); }
    if (v.error) throw new Error(`execute failed: ${JSON.stringify(v.error).slice(0, 300)}`);
    return v.result ?? null;
  };
  const page = {
    open: async (url) => (await execute('const tab = tandem.openTab(); tandem.navigate(tab, params.url); return { tab };', { url })).tab,
    click: (tab, pattern) => execute(`return tandem.evaluate(params.tab, ${CLICK}, params.p);`, { tab, p: pattern }),
    probe: (tab, opts) => execute(`
      const page = tandem.evaluate(params.tab, ${PROBE}, params.opts);
      let snapshot = null;
      try { snapshot = tandem.snapshot(params.tab).text; } catch (e) { snapshot = String(e); }
      return { page, snapshot };`, { tab, opts }),
    text: (tab) => execute('return tandem.evaluate(params.tab, () => document.body ? document.body.innerText : \'\');', { tab }),
    close: (tab) => execute('tandem.closeTab(params.tab); return true;', { tab }).catch(() => {}),
  };
  const done = async () => {
    bridge.stdin.end();
    await stop(pid);
    const blocked = (readFileSync(log, 'utf8').match(/blocked/gi) || []).length;
    const version = readFileSync(`${app}/Contents/Info.plist`, 'utf8').match(/CFBundleShortVersionString<\/key>\s*<string>([^<]+)/)?.[1];
    rmSync(dir, { recursive: true, force: true });
    return { blockedLogLines: blocked, version };
  };
  return { page, done };
}

// Chrome, over DevTools.
async function connect(url) {
  const ws = new WebSocket(url);
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = () => j(new Error('DevTools connection failed')); });
  let id = 0;
  const pending = new Map();
  ws.onmessage = (e) => { const m = JSON.parse(e.data); if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); } };
  const send = (method, params = {}) => new Promise((r) => { id += 1; pending.set(id, r); ws.send(JSON.stringify({ id, method, params })); });
  return { send, close: () => ws.close() };
}

async function chrome(args) {
  const dir = mkdtempSync('/tmp/tandem-privacy-chrome.');
  const flags = [
    `--user-data-dir=${dir}`, '--remote-debugging-port=0', '--no-first-run', '--no-default-browser-check',
    '--mute-audio', '--window-size=1280,820', '--window-position=-32000,-32000',
    '--disable-backgrounding-occluded-windows', '--disable-renderer-backgrounding', '--disable-background-timer-throttling',
  ];
  if (args.extension) flags.push(`--load-extension=${args.extension}`, '--disable-features=DisableLoadExtensionCommandLineSwitch');
  execFileSync('open', ['-g', '-j', '-n', '-a', args.chrome, '--args', ...flags, 'about:blank']);
  let port = 0;
  let info = null;
  for (let i = 0; i < 80 && !info; i++) {
    try {
      port = Number(readFileSync(join(dir, 'DevToolsActivePort'), 'utf8').split('\n')[0]);
      info = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json();
    } catch (e) { await sleep(250); }
  }
  if (!info) throw new Error('Chrome did not open its DevTools port');
  const main = `^${args.chrome.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}/Contents/MacOS/[^/]+ .*--user-data-dir=${dir}( |$)`;
  const pid = Number(spawnSync('pgrep', ['-f', main]).stdout.toString().trim().split('\n')[0]);
  const browser = await connect(info.webSocketDebuggerUrl);
  // An extension's service worker shows up as a target once it has started.
  await sleep(4000);
  const targets = (await browser.send('Target.getTargets')).result?.targetInfos || [];
  const extensions = targets.filter((t) => t.url.startsWith('chrome-extension://')).map((t) => t.title || t.url);
  const tabs = new Map();
  const evaluate = async (tab, expression) => {
    const r = await timeout(tabs.get(tab).send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true, userGesture: true }), 60000, 'evaluate');
    if (r.result?.exceptionDetails) throw new Error(r.result.exceptionDetails.exception?.description || 'threw');
    return r.result?.result?.value ?? null;
  };
  const page = {
    open: async (url) => {
      const made = await browser.send('Target.createTarget', { url: 'about:blank', background: true });
      const tab = made.result.targetId;
      const s = await connect(`ws://127.0.0.1:${port}/devtools/page/${tab}`);
      tabs.set(tab, s);
      await s.send('Page.enable');
      await s.send('Emulation.setFocusEmulationEnabled', { enabled: true });
      await timeout(s.send('Page.navigate', { url }), 30000, 'navigation');
      // Like tandem.navigate, wait for the page to load.
      for (let i = 0; i < 120; i++) {
        const st = await s.send('Runtime.evaluate', { expression: 'document.readyState', returnByValue: true });
        if (st.result?.result?.value === 'complete') break;
        await sleep(250);
      }
      return tab;
    },
    click: (tab, pattern) => evaluate(tab, `(${CLICK})(${JSON.stringify(pattern)})`),
    text: (tab) => evaluate(tab, 'document.body ? document.body.innerText : ""'),
    probe: async (tab, opts) => ({ page: await evaluate(tab, `(${PROBE})(${JSON.stringify(opts)})`), snapshot: null }),
    close: async (tab) => { tabs.get(tab)?.close(); await browser.send('Target.closeTarget', { targetId: tab }); },
  };
  const done = async () => {
    browser.close();
    await stop(pid);
    rmSync(dir, { recursive: true, force: true });
    return { version: info.Browser, extensions };
  };
  return { page, done };
}

async function main() {
  const args = parseArgs(process.argv.slice(2));
  const tests = TESTS.filter((t) => (!args.only.length || args.only.includes(t.name)) && (!t.webrtc || args.webrtc === 'on'));
  const b = args.browser === 'chrome' ? await chrome(args) : await tandem(args, args.browser === 'tandem');
  const results = [];
  try {
    for (const t of tests) {
      const r = { name: t.name, url: t.url, error: null };
      let tab = null;
      try {
        tab = await b.page.open(t.url);
        await sleep(t.wait);
        if (t.click) {
          r.clicked = await b.page.click(tab, t.click);
          const until = new RegExp(t.until, 'i');
          for (let waited = 0; waited < t.after; waited += 5000) {
            await sleep(5000);
            const text = await b.page.text(tab).catch(() => '');
            if (until.test(text || '')) break;
          }
        }
        Object.assign(r, await b.page.probe(tab, { webrtc: !!t.webrtc, marks: !!t.marks }));
      } catch (e) { r.error = String(e.message || e).slice(0, 400); }
      if (tab) await b.page.close(tab);
      process.stderr.write(`${args.browser} ${t.name}${r.error ? ` error: ${r.error}` : ''}\n`);
      results.push(r);
    }
  } finally {
    const meta = await b.done();
    execFileSync('mkdir', ['-p', join(args.out, '..')]);
    writeFileSync(args.out, JSON.stringify({ browser: args.browser, date: new Date().toISOString(), ...meta, results }, null, 1));
    process.stderr.write(`wrote ${args.out}\n`);
  }
}

main().catch((e) => { process.stderr.write(`${e.stack || e}\n`); process.exit(1); });
