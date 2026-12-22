// Checks links prerendered on hover in a background tandem run.
//
//   just prerender-check            # after just bundle-shell
//   node scripts/check/prerender-check.mjs <tandem-shell.app>
//
// Launches tandem in the background on a temp profile, drives its tab over
// DevTools through the tab target, as Puppeteer does, and reads the human's
// tabs as the app sees them over MCP. The address bar and the lock read that
// same URL. Exits 1 if any check fails. Needs no network: pages come from a
// local server that is also the browser's proxy, so they have a real-looking
// host, which link ahead does not treat as a local network.
import http from 'node:http';
import { spawn, execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const app = process.argv[2] && path.resolve(process.argv[2]);
if (!app) {
  console.error('usage: node scripts/check/prerender-check.mjs <tandem-shell.app>');
  process.exit(2);
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const failures = [];
const check = (ok, what, detail = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? ` (${detail})` : ''}`);
  if (!ok) failures.push(what);
};

// Pages. `a` links to `b` and to `opener`, whose scripts try to open a popup,
// another app and a tandem link while it is prerendered. `b` routes its link
// to `c` itself, as YouTube and GitHub do, and links to `d` plainly.
const HOST = 'prerender.test';
const SRV = `http://${HOST}`;
const reqs = [];
const page = (name, body = '') => `<!doctype html><title>${name}</title>
<style>a{display:block;font-size:40px;padding:40px}</style>
<script>
const b = (ev) => fetch('/beacon?page=${name}&ev=' + ev + '&prerendering=' + document.prerendering, {cache:'no-store'});
b('script');
document.addEventListener('prerenderingchange', () => b('activated'));
</script>
${body}
<p>${'filler '.repeat(200)}</p>`;
const OPENER = `<script>
window.open('/popup.html');
const f = (src) => { const i = document.createElement('iframe'); i.src = src; document.body.append(i); };
addEventListener('DOMContentLoaded', () => { f('zoommtg://prerender.test/join'); f('tandem://settings'); });
</script>`;
const ROUTER = `<a id=route href="/c.html">to c</a><a id=d href="/d.html">to d</a>
<script>
document.getElementById('route').addEventListener('click', (e) => {
  e.preventDefault();
  history.pushState({}, '', '/c.html');
});
</script>`;
const server = http.createServer((req, res) => {
  // As a proxy, the request line holds the whole URL.
  const full = new URL(req.url, `http://${req.headers.host}`);
  reqs.push({ t: Date.now(), path: full.pathname + full.search, purpose: req.headers['sec-purpose'] || '' });
  const html = (s) => { res.writeHead(200, { 'content-type': 'text/html', 'cache-control': 'no-store' }); res.end(s); };
  switch (full.pathname) {
    case '/a.html': return html(page('a', '<a id=b href="/b.html">to b</a><a id=opener href="/opener.html">to opener</a>'));
    case '/b.html': return html(page('b', ROUTER));
    case '/c.html': return html(page('c'));
    case '/d.html': return html(page('d'));
    case '/opener.html': return html(page('opener', OPENER));
    case '/popup.html': return html(page('popup'));
    case '/self.html': return html(page('self', `<script type=speculationrules>{"prerender":[{"source":"list","urls":["/b.html?from=self"],"eagerness":"immediate"}]}</script>`));
    default: res.writeHead(204); res.end();
  }
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const proxy = `127.0.0.1:${server.address().port}`;

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'tandem-prerender-'));
const port = 9300 + Math.floor(Math.random() * 500);
const env = [
  `TANDEM_PROFILE=${dir}/profile`, `TANDEM_SOCKET=${dir}/t.sock`, `TANDEM_CEF_CACHE=${dir}/cef`,
  'TANDEM_LAUNCH_BACKGROUND=1', 'TANDEM_TELEMETRY=off', 'NO_COLOR=1', 'RUST_LOG=info',
  `TANDEM_CHROMIUM_SWITCHES=--remote-debugging-port=${port} --remote-allow-origins=* --proxy-server=http://${proxy} --proxy-bypass-list=<-loopback>`,
];
const logFile = `${dir}/app.log`;
const args = ['-g', '-j', '-n', '-a', app, '--stdout', logFile, '--stderr', logFile];
for (const e of env) args.push('--env', e);
args.push('--args', `${SRV}/a.html`);
execFileSync('open', args);
const shell = `${app}/Contents/MacOS/tandem-shell`;
let pid = '';
for (let i = 0; i < 100 && !pid; i++) {
  await sleep(100);
  try { pid = execFileSync('pgrep', ['-n', '-f', `^${shell}`]).toString().trim(); } catch {}
}
const quit = () => { try { execFileSync('kill', ['-TERM', pid]); } catch {} };
const bail = (why) => { console.error(`error: ${why}`); console.error(`log: ${logFile}`); quit(); process.exit(1); };
if (!pid) bail('tandem did not start');

const getJSON = async (p) => (await fetch(`http://127.0.0.1:${port}${p}`)).json();
let target;
for (let i = 0; i < 200 && !target; i++) {
  await sleep(100);
  try { target = (await getJSON('/json/list')).find((t) => t.type === 'page' && t.url.startsWith(SRV)); } catch {}
}
if (!target) bail('no page');
const ws = new WebSocket((await getJSON('/json/version')).webSocketDebuggerUrl);
await new Promise((r) => ws.addEventListener('open', r));
let id = 0;
const waits = new Map();
const events = [];
ws.addEventListener('message', (m) => {
  const msg = JSON.parse(m.data);
  if (msg.id && waits.has(msg.id)) { waits.get(msg.id)(msg); waits.delete(msg.id); } else events.push(msg);
});
const call = (method, params = {}, sessionId) => new Promise((r) => {
  const i = ++id; waits.set(i, r); ws.send(JSON.stringify({ id: i, method, params, sessionId }));
});
const tabs = (await call('Target.getTargets', { filter: [{ type: 'tab' }] })).result.targetInfos;
const tab = tabs.find((t) => t.url === target.url) || tabs[0];
if (!tab) bail('no tab target');
const tabS = (await call('Target.attachToTarget', { targetId: tab.targetId, flatten: true })).result.sessionId;
await call('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: true }, tabS);
await sleep(300);
const pageS = events.find((e) => e.method === 'Target.attachedToTarget' && e.sessionId === tabS && e.params.targetInfo.type === 'page')?.params.sessionId;
if (!pageS) bail('no page session');
await call('Preload.enable', {}, pageS);
const ev = async (expr) => (await call('Runtime.evaluate', { expression: expr, returnByValue: true }, pageS)).result?.result?.value;
const mouse = (type, x, y, extra = {}) => call('Input.dispatchMouseEvent', {
  type, x, y, button: type === 'mouseMoved' ? 'none' : 'left', clickCount: type === 'mouseMoved' ? 0 : 1, ...extra,
}, pageS);
const mcp = (code) => {
  const input = [
    { jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'prerender-check', version: '1' } } },
    { jsonrpc: '2.0', method: 'notifications/initialized' },
    { jsonrpc: '2.0', id: 2, method: 'tools/call', params: { name: 'execute', arguments: { code } } },
  ].map((x) => JSON.stringify(x)).join('\n') + '\n';
  return new Promise((resolve) => {
    const p = spawn(`${app}/Contents/MacOS/tandem-mcp`, ['--no-launch'], { env: { ...process.env, TANDEM_SOCKET: `${dir}/t.sock` } });
    let out = '';
    p.stdout.on('data', (d) => {
      out += d;
      const line = out.split('\n').find((l) => l.includes('"id":2'));
      if (line) { p.kill(); resolve(JSON.parse(line).result?.content?.map((c) => c.text).join('\n') ?? ''); }
    });
    p.stdin.write(input);
    setTimeout(() => { p.kill(); resolve(''); }, 15000);
  });
};
// The human's tabs as the app's model holds them: what the address bar shows.
const humanTabs = async () => {
  const text = await mcp('return JSON.stringify(tandem.listHumanTabs().map(t => ({ url: t.url, title: t.title })))');
  try { return JSON.parse(JSON.parse(text).result); } catch { return []; }
};
const prerendered = (file) => events.some((e) => e.method === 'Preload.prerenderStatusUpdated'
  && e.params.status === 'Ready' && (e.params.key?.url || '').includes(file));
const waitFor = async (f, ms) => { const end = Date.now() + ms; while (Date.now() < end) { if (await f()) return true; await sleep(50); } return false; };
const centre = async (sel) => JSON.parse(await ev(`JSON.stringify((() => { const r = document.querySelector('${sel}').getBoundingClientRect(); return { x: r.x + 60, y: r.y + r.height / 2 }; })())`));
const appLog = () => { try { return fs.readFileSync(logFile, 'utf8'); } catch { return ''; } };

await waitFor(async () => (await ev('document.readyState')) === 'complete', 5000);
await sleep(500);
const b = await centre('#b');
const opener = await centre('#opener');
const away = { x: 900, y: 700 };

console.log('1. rest on a link, then leave it');
await mouse('mouseMoved', b.x, b.y);
check(await waitFor(() => prerendered('/b.html'), 3000), 'a rested-on link is prerendered');
let human = await humanTabs();
check(human.length === 1 && human[0].url === `${SRV}/a.html`, 'the address stays on the page while a link is prerendered', JSON.stringify(human));
await mouse('mouseMoved', away.x, away.y);
await sleep(800);
human = await humanTabs();
check(human[0]?.url === `${SRV}/a.html`, 'the address stays after the pointer leaves', human[0]?.url);

console.log('2. press on a link, drag off, let go');
await mouse('mouseMoved', b.x, b.y); await sleep(200);
await mouse('mousePressed', b.x, b.y); await sleep(150);
await mouse('mouseMoved', away.x, away.y, { buttons: 1 }); await mouse('mouseReleased', away.x, away.y);
await sleep(800);
human = await humanTabs();
check((await ev('location.pathname')) === '/a.html' && human[0]?.url === `${SRV}/a.html`, 'a cancelled press stays on the page', human[0]?.url);

console.log('3. a prerendered page opens nothing');
const before = reqs.length;
await mouse('mouseMoved', opener.x, opener.y);
check(await waitFor(() => prerendered('/opener.html'), 3000), 'the opener page is prerendered');
await sleep(1000);
await mouse('mouseMoved', away.x, away.y);
await sleep(600);
const log = appLog();
human = await humanTabs();
check(human.length === 1, 'no new tab or window', `${human.length} tabs`);
check(!reqs.slice(before).some((r) => r.path.startsWith('/popup.html')), 'no popup loaded');
check(!/page asked to open another app/.test(log), 'no other app asked for');
check(!/page went to a tandem link/.test(log), 'no tandem link followed');

console.log('4. click a prerendered link');
await mouse('mouseMoved', b.x, b.y);
await waitFor(() => prerendered('/b.html'), 3000);
await sleep(200);
await mouse('mousePressed', b.x, b.y); await sleep(100); await mouse('mouseReleased', b.x, b.y);
const shown = await waitFor(async () => (await humanTabs())[0]?.url === `${SRV}/b.html`, 3000);
human = await humanTabs();
check(shown && human[0]?.title === 'b', 'the address and title show the clicked page', JSON.stringify(human));
// Chromium's `Success` goes to the shown page's session, not this one.
check(reqs.some((r) => r.path.startsWith('/beacon?page=b&ev=activated')), 'the click showed the prerender: the page heard prerenderingchange');

console.log('5. a page that routes its own links loads nothing ahead');
// The shown page is the prerendered one, a new page target.
const bPage = (await call('Target.getTargets', { filter: [{ type: 'page' }] })).result.targetInfos
  .find((t) => t.url === `${SRV}/b.html`);
// Its session through the tab target: a page attached on its own never prerenders.
const bS = bPage && events.filter((e) => e.method === 'Target.attachedToTarget' && e.sessionId === tabS
  && e.params.targetInfo.targetId === bPage.targetId).at(-1)?.params.sessionId;
if (bS) {
  await call('Preload.enable', {}, bS);
  const evB = async (expr) => (await call('Runtime.evaluate', { expression: expr, returnByValue: true }, bS)).result?.result?.value;
  const mouseB = (type, x, y) => call('Input.dispatchMouseEvent', {
    type, x, y, button: type === 'mouseMoved' ? 'none' : 'left', clickCount: type === 'mouseMoved' ? 0 : 1,
  }, bS);
  const at = async (sel) => JSON.parse(await evB(`JSON.stringify((() => { const r = document.querySelector('${sel}').getBoundingClientRect(); return { x: r.x + 60, y: r.y + r.height / 2 }; })())`));
  const route = await at('#route');
  const d = await at('#d');
  await mouseB('mouseMoved', route.x, route.y);
  check(await waitFor(() => prerendered('/c.html'), 3000), 'before it routes, a rested-on link is prerendered');
  await mouseB('mousePressed', route.x, route.y); await sleep(100); await mouseB('mouseReleased', route.x, route.y);
  await sleep(300);
  check((await evB('location.pathname')) === '/c.html', 'the page routed the click itself');
  const routedFrom = reqs.length;
  await mouseB('mouseMoved', d.x, d.y);
  await sleep(1500);
  await mouseB('mousePressed', d.x, d.y); await sleep(100);
  await mouseB('mouseMoved', away.x, away.y); await mouseB('mouseReleased', away.x, away.y);
  await sleep(500);
  check(!prerendered('/d.html'), 'after it routes, a rested-on link is not prerendered');
  check(!reqs.slice(routedFrom).some((r) => r.path.startsWith('/d.html')), 'after it routes, a pressed link is not fetched');
} else {
  check(false, 'the shown page has a session');
}

console.log('6. an agent tab never prerenders');
const agentFrom = reqs.length;
await mcp(`await tandem.navigate("${SRV}/self.html"); return "ok"`);
await sleep(2500);
// A refused prerender may still fetch the document. Its scripts never run.
check(!reqs.slice(agentFrom).some((r) => r.path.startsWith('/beacon?page=b')), "an agent page's own prerender rule runs nothing");

let alive = true;
try { execFileSync('kill', ['-0', pid]); } catch { alive = false; }
check(alive, 'tandem is still running');
let left = '';
try { execFileSync(new URL('quit_app.py', import.meta.url).pathname, [pid]); } catch (e) { left = String(e.stdout || e.message); }
check(!left, 'tandem quits cleanly on SIGTERM', left.trim());
const crashes = appLog().split('\n').filter((l) => /check failed|fatal|connection retry/i.test(l));
check(crashes.length === 0, 'no crash lines in the log', crashes.slice(0, 3).join(' | '));
server.close();
ws.close();
if (failures.length) {
  console.log(`${failures.length} failed. Log: ${logFile}`);
  process.exit(1);
}
fs.rmSync(dir, { recursive: true, force: true });
console.log('all passed');
process.exit(0);
