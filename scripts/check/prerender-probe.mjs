// Usage: node scripts/check/prerender-probe.mjs <tandem-shell.app> [on|off]. Hold the bench lock.
// See docs/research/prerender-decision.md.
// Side effects of prerender on press in a background tandem run.
// node probe.mjs <app> <variant: on|off>
import http from 'node:http';
import { spawn, execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const app = process.argv[2];
const variant = process.argv[3] || 'on';
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const log = [];
const note = (...a) => { const l = a.map((x) => typeof x === 'string' ? x : JSON.stringify(x)).join(' '); log.push(l); console.log(l); };

// Candidate ad paths. Which ones the blocker stops shows in the server log.
// Paths EasyList and EasyPrivacy block on any site, and one they do not. A
// request that never reaches the server was blocked.
const ADS = ['/__utm.js', '/jquery.adi.js', '/_lib/ga.js', '/lib.js'];
const reqs = [];
const page = (name, extra = '') => `<!doctype html><title>${name}</title>
<style>a{display:block;font-size:40px;padding:40px}</style>
<script>
const q = new URLSearchParams(location.search);
const who = q.get('who') || '';
const b = (ev) => fetch('/beacon?page=${name}&who=' + who + '&ev=' + ev + '&prerendering=' + document.prerendering + '&vis=' + document.visibilityState, {cache:'no-store'});
b('script');
document.addEventListener('prerenderingchange', () => b('activated'));
document.addEventListener('visibilitychange', () => b('vis-' + document.visibilityState));
addEventListener('load', () => b('load'));
</script>
${ADS.map((a) => `<script src="${a}?from=${name}"></script>`).join('\n')}
${extra}
<p>${'filler '.repeat(400)}</p>`;
const server = http.createServer((req, res) => {
  const full = new URL(req.url, `http://${req.headers.host}`);
  reqs.push({ t: Date.now(), url: full.host + full.pathname + full.search, purpose: req.headers['sec-purpose'] || '' });
  const u = new URL(req.url, 'http://x');
  const html = (s) => { res.writeHead(200, { 'content-type': 'text/html', 'cache-control': 'no-store' }); res.end(s); };
  if (u.pathname === '/a.html') return html(page('a', '<a id=l href="/b.html">go to b</a>'));
  if (u.pathname === '/b.html') return html(page('b'));
  if (u.pathname === '/c.html') return html(page('c'));
  if (u.pathname === '/self.html') return html(page('self', `<script type=speculationrules>{"prerender":[{"source":"list","urls":["/c.html?who=${u.searchParams.get('who')}"],"eagerness":"immediate"}]}</script>`));
  res.writeHead(200, { 'content-type': 'text/javascript' }); res.end('');
});
await new Promise((r) => server.listen(0, r));
// localtest.me resolves to this machine, but link ahead does not count it as
// a local network, as it does 127.0.0.1.
const SRV = `http://localtest.me:${server.address().port}`;

const dir = fs.mkdtempSync('/tmp/tp-');
const port = 9300 + Math.floor(Math.random() * 500);
const env = [
  `TANDEM_PROFILE=${dir}/profile`, `TANDEM_SOCKET=${dir}/t.sock`, `TANDEM_CEF_CACHE=${dir}/cef`,
  'TANDEM_LAUNCH_BACKGROUND=1', 'TANDEM_TELEMETRY=off', 'NO_COLOR=1', 'RUST_LOG=info',
  // Link ahead is on for everyone. `on` lets a patched CEF prerender. Pass the
  // press wiring's own flag in PROBE_ENV, space separated, once it exists.
  ...(process.env.PROBE_ENV || '').split(' ').filter(Boolean),
  `TANDEM_CHROMIUM_SWITCHES=--remote-debugging-port=${port} --remote-allow-origins=*${variant === 'on' ? ' --enable-cef-prerender' : ''}`,
];
const logFile = `${dir}/app.log`;
const args = ['-g', '-j', '-n', '-a', app, '--stdout', logFile, '--stderr', logFile];
for (const e of env) args.push('--env', e);
args.push('--args', `${SRV}/a.html`);
execFileSync('open', args);
const shell = `${app}/Contents/MacOS/tandem-shell`;
let pid = '';
for (let i = 0; i < 100 && !pid; i++) { await sleep(100); try { pid = execFileSync('pgrep', ['-n', '-f', `^${shell}`]).toString().trim(); } catch {} }
note('pid', pid, 'dir', dir);
process.on('uncaughtException', (e) => { console.log('error', e.message, JSON.stringify(reqs.slice(0, 10))); try { execFileSync('kill', ['-TERM', pid]); } catch {} process.exit(1); });

const getJSON = async (p) => (await fetch(`http://127.0.0.1:${port}${p}`)).json();
let target;
for (let i = 0; i < 200 && !target; i++) { await sleep(100); try { target = (await getJSON('/json/list')).find((t) => t.type === 'page' && t.url.startsWith(SRV)); } catch {} }
if (!target) throw new Error('no page');
const ver = await getJSON('/json/version');
const ws = new WebSocket(ver.webSocketDebuggerUrl);
await new Promise((r) => ws.addEventListener('open', r));
let id = 0; const waits = new Map(); const events = [];
ws.addEventListener('message', (m) => {
  const msg = JSON.parse(m.data);
  if (msg.id && waits.has(msg.id)) { waits.get(msg.id)(msg); waits.delete(msg.id); } else events.push(msg);
});
const call = (method, params = {}, sessionId) => new Promise((r) => { const i = ++id; waits.set(i, r); ws.send(JSON.stringify({ id: i, method, params, sessionId })); });
let tab;
for (let i = 0; i < 50 && !tab; i++) {
  const tabs = (await call('Target.getTargets', { filter: [{ type: 'tab' }] })).result.targetInfos;
  tab = tabs.find((t) => t.url === target.url) || (tabs.length === 1 ? tabs[0] : undefined);
  if (!tab) await sleep(100);
}
if (!tab) { execFileSync('kill', ['-TERM', pid]); throw new Error('no tab target'); }
const att = await call('Target.attachToTarget', { targetId: tab.targetId, flatten: true });
const tabS = att.result.sessionId;
await call('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: true }, tabS);
await sleep(300);
let pageS = events.find((e) => e.method === 'Target.attachedToTarget' && e.sessionId === tabS && e.params.targetInfo.type === 'page').params.sessionId;
await call('Preload.enable', {}, pageS);
await call('Page.enable', {}, pageS);
const ev = async (expr, s = pageS) => (await call('Runtime.evaluate', { expression: expr, returnByValue: true }, s)).result?.result?.value;
const mouse = (type, x, y, extra = {}) => call('Input.dispatchMouseEvent', { type, x, y, button: type === 'mouseMoved' ? 'none' : 'left', clickCount: type === 'mouseMoved' ? 0 : 1, ...extra }, pageS);
const mcp = (code) => {
  const input = [
    { jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'probe', version: '1' } } },
    { jsonrpc: '2.0', method: 'notifications/initialized' },
    { jsonrpc: '2.0', id: 2, method: 'tools/call', params: { name: 'execute', arguments: { code } } },
  ].map((x) => JSON.stringify(x)).join('\n') + '\n';
  return new Promise((resolve) => {
    const p = spawn(`${app}/Contents/MacOS/tandem-mcp`, ['--no-launch'], { env: { ...process.env, TANDEM_SOCKET: `${dir}/t.sock` } });
    let out = '';
    p.stdout.on('data', (d) => { out += d; const line = out.split('\n').find((l) => l.includes('"id":2')); if (line) { p.kill(); resolve(JSON.parse(line).result?.content?.map((c) => c.text).join('\n')); } });
    p.stdin.write(input);
    setTimeout(() => { p.kill(); resolve('mcp timeout: ' + out.slice(0, 300)); }, 15000);
  });
};
const statuses = () => events.filter((e) => e.method?.startsWith('Preload.') && e.method.endsWith('StatusUpdated')).map((e) => `${e.method.replace('Preload.', '')} ${e.params.status} ${e.params.prerenderStatus || ''} ${e.params.key?.url || e.params.prefetchUrl || ''}`);
const humanTabs = () => mcp('return tandem.listHumanTabs().map(t => t.url + " | " + t.title)');

await sleep(1500);
note('page', await ev('location.href + " " + document.readyState + " " + !!document.getElementById("l")'), target.url);
const r = await ev('JSON.stringify((() => { const r = document.getElementById("l").getBoundingClientRect(); return { x: r.x + 60, y: r.y + r.height / 2 }; })())');
const { x, y } = JSON.parse(r);
note('--- 1. press on the link, drag off, release elsewhere (no click)');
await mouse('mouseMoved', x, y); await sleep(150);
await mouse('mousePressed', x, y); await sleep(800);
await mouse('mouseMoved', x, y + 300, { buttons: 1 }); await mouse('mouseReleased', x, y + 300);
await sleep(1500);
note('location', await ev('location.href'));
note('statuses', statuses());
note('human tabs', await humanTabs());
note('--- 2. click the link');
const t0 = Date.now();
await mouse('mouseMoved', x, y); await sleep(150);
await mouse('mousePressed', x, y); await sleep(100); await mouse('mouseReleased', x, y);
await sleep(2000);
let loc = await ev('location.href');
note('location after click (old session)', loc);
const cur = (await call('Target.getTargets', {})).result.targetInfos.filter((t) => t.type === 'page').map((t) => `${t.subtype || ''} ${t.url}`);
note('targets', cur);
note('statuses', statuses());
note('human tabs', await humanTabs());
note('--- 3. page-authored prerender rule, human tab');
// A shown prerender is a new page in the tab: follow its session.
const shown = events.filter((e) => e.method === 'Target.attachedToTarget' && e.sessionId === tabS && e.params.targetInfo.type === 'page').pop();
if (shown) pageS = shown.params.sessionId;
await call('Page.navigate', { url: `${SRV}/self.html?who=human` }, pageS);
await sleep(2500);
note('--- 4. page-authored prerender rule, agent tab');
note('agent', await mcp(`await tandem.navigate("${SRV}/self.html?who=agent"); return tandem.listTabs()`));
await sleep(3000);
note('statuses', statuses());
note('--- requests');
for (const q of reqs) note(q.t - t0, q.purpose, q.url);
let alive = true; try { execFileSync('kill', ['-0', pid]); } catch { alive = false; }
note('alive', alive);
try { execFileSync('kill', ['-TERM', pid]); } catch {}
await sleep(3000);
const appLog = fs.readFileSync(logFile, 'utf8');
note('log lines matching crash|fatal|terminated|check failed|prerender:');
for (const l of appLog.split('\n').filter((l) => /crash|fatal|terminat|check failed|prerender|connection retry/i.test(l))) note('  ' + l.slice(0, 300));

server.close(); ws.close();
process.exit(0);
