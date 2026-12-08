// What sharing a renderer between a site's tabs costs, in a background launch.
//
//   node scripts/check/renderer-share-check.mjs <tandem-shell.app> ["<switches>"]
//
// Opens four tabs on one site and one on another through a local proxy, so the
// names are real sites and not localhost, then counts renderers, crashes the first
// tab and sees which tabs went with it. Then an agent opens a tab on the same site
// through MCP, and the probe checks it got a process of its own and that crashing
// it leaves the human's tabs alone. Last it busies a fresh tab's main thread and
// times how long the site's other tabs and the other site take to answer. The
// second argument goes to TANDEM_CHROMIUM_SWITCHES, such as "--process-per-site".
// TANDEM_SHARE_RENDERERS passes through, so `TANDEM_SHARE_RENDERERS=1` checks
// tandem's capped sharing, which needs CEF patch 0011. Tabs open first and
// DevTools attaches after, as Chromium's process reuse skips a process with
// DevTools attached unless patch 0011 is on. See
// docs/research/instant-everything/safe-renderer-sharing.md and PR #412.
import http from 'node:http';
import { execFileSync, spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const app = process.argv[2] && path.resolve(process.argv[2]);
const extra = process.argv[3] || '';
if (!app) {
  console.error('usage: node scripts/check/renderer-share-check.mjs <tandem-shell.app> ["<switches>"]');
  process.exit(2);
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const server = http.createServer((req, res) => {
  res.writeHead(200, { 'content-type': 'text/html' });
  res.end(`<!doctype html><title>${req.headers.host}${req.url}</title><p>${'text '.repeat(500)}</p>`);
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const proxy = `127.0.0.1:${server.address().port}`;

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'tandem-share-'));
const port = 9300 + Math.floor(Math.random() * 500);
const env = [
  `TANDEM_PROFILE=${dir}/profile`, `TANDEM_SOCKET=${dir}/t.sock`, `TANDEM_CEF_CACHE=${dir}/cef`,
  'TANDEM_LAUNCH_BACKGROUND=1', 'TANDEM_TELEMETRY=off', 'TANDEM_APPROVALS=0', 'NO_COLOR=1',
  `TANDEM_SHARE_RENDERERS=${process.env.TANDEM_SHARE_RENDERERS || '0'}`,
  `TANDEM_CHROMIUM_SWITCHES=--remote-debugging-port=${port} --remote-allow-origins=* --proxy-server=http://${proxy} --proxy-bypass-list=<-loopback> ${extra}`,
];
const logFile = `${dir}/app.log`;
const args = ['-g', '-j', '-n', '-a', app, '--stdout', logFile, '--stderr', logFile];
for (const e of env) args.push('--env', e);
args.push('--args', 'http://b.test/0');
execFileSync('open', args);
const shell = `${app}/Contents/MacOS/tandem-shell`;
let pid = '';
for (let i = 0; i < 100 && !pid; i++) {
  await sleep(100);
  try { pid = execFileSync('pgrep', ['-n', '-f', `^${shell}`]).toString().trim(); } catch {}
}
// SIGTERM, then SIGKILL after 15 s, as scripts/dev/launch-test.sh does.
const quit = () => {
  try { execFileSync('kill', ['-TERM', pid]); } catch { return; }
  for (let i = 0; i < 150; i++) {
    try { execFileSync('kill', ['-0', pid]); } catch { return; }
    execFileSync('sleep', ['0.1']);
  }
  console.error('tandem did not quit in 15 s, killed');
  try { execFileSync('kill', ['-KILL', pid]); } catch {}
};
const bail = (why) => { console.error(`error: ${why}`); console.error(`log: ${logFile}`); quit(); process.exit(1); };
if (!pid) bail('tandem did not start');

const base = `http://127.0.0.1:${port}`;
const getJSON = async (p, method = 'GET') => (await fetch(`${base}${p}`, { method })).json();
for (let i = 0; i < 200; i++) {
  await sleep(100);
  try { if ((await getJSON('/json/list')).some((t) => t.url.startsWith('http://b.test/0'))) break; } catch {}
}
const open = async (url) => { const t = await getJSON(`/json/new?${url}`, 'PUT'); await sleep(1500); return t.id; };

const ws = new WebSocket((await getJSON('/json/version')).webSocketDebuggerUrl);
await new Promise((r) => ws.addEventListener('open', r));
let id = 0;
const waits = new Map();
const crashed = new Set();
const sessions = new Map();
ws.addEventListener('message', (m) => {
  const msg = JSON.parse(m.data);
  if (msg.id && waits.has(msg.id)) { waits.get(msg.id)(msg); waits.delete(msg.id); }
  if (msg.method === 'Inspector.targetCrashed') crashed.add(sessions.get(msg.sessionId));
});
const call = (method, params = {}, sessionId, ms = 5000) => new Promise((r) => {
  const i = ++id;
  const t = setTimeout(() => { waits.delete(i); r({ timeout: true }); }, ms);
  waits.set(i, (msg) => { clearTimeout(t); r(msg); });
  ws.send(JSON.stringify({ id: i, method, params, sessionId }));
});
const attach = async (targetId, name) => {
  const s = (await call('Target.attachToTarget', { targetId, flatten: true })).result.sessionId;
  sessions.set(s, name);
  await call('Inspector.enable', {}, s);
  return s;
};
const renderers = async () => (await call('SystemInfo.getProcessInfo')).result.processInfo.filter((p) => p.type === 'renderer').length;
const answer = async (s) => {
  const t0 = performance.now();
  const r = await call('Runtime.evaluate', { expression: '1', returnByValue: true }, s, 4000);
  return r.timeout ? 'no answer in 4 s' : r.error ? `error: ${r.error.message}` : `${Math.round(performance.now() - t0)} ms`;
};

// An agent's tab through tandem's MCP bridge, as an agent opens one.
const agentTab = async (url) => {
  const mcp = spawn(`${app}/Contents/MacOS/tandem-mcp`, ['--no-launch'], {
    env: { ...process.env, TANDEM_SOCKET: `${dir}/t.sock` }, stdio: ['pipe', 'pipe', 'ignore'],
  });
  let buf = '';
  const replies = new Map();
  mcp.stdout.on('data', (d) => {
    buf += d;
    let n;
    while ((n = buf.indexOf('\n')) >= 0) {
      const line = buf.slice(0, n); buf = buf.slice(n + 1);
      try { const m = JSON.parse(line); if (m.id && replies.has(m.id)) replies.get(m.id)(m); } catch {}
    }
  });
  let rid = 0;
  const rpc = (method, params) => new Promise((r) => {
    const i = ++rid; replies.set(i, r);
    mcp.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: i, method, params }) + '\n');
  });
  await rpc('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'share-check', version: '1' } });
  mcp.stdin.write(JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }) + '\n');
  const code = `const t = await tandem.openTab(); await tandem.navigate(t, ${JSON.stringify(url)}); return t;`;
  const reply = await Promise.race([rpc('tools/call', { name: 'execute', arguments: { code } }), sleep(30000)]);
  mcp.stdin.end();
  return reply?.result?.content?.[0]?.text ?? 'no answer';
};
const pageTarget = async (url) => (await getJSON('/json/list')).find((t) => t.type === 'page' && t.url === url)?.id;

console.log(`switches: ${extra || '(none)'}, TANDEM_SHARE_RENDERERS=${process.env.TANDEM_SHARE_RENDERERS || '0'}`);
const r0 = await renderers();
const tabs = {};
for (const name of ['a1', 'a2', 'a3', 'a4']) tabs[name] = await open(`http://a.test/${name}`);
const r1 = await renderers();
tabs.b1 = await open('http://b.test/b1');
const r2 = await renderers();
console.log(`renderers: ${r0} with b.test/0, +${r1 - r0} for a.test x4, +${r2 - r1} for b.test x1 more`);

const s = {};
for (const [name, t] of Object.entries(tabs)) s[name] = await attach(t, name);
await call('Page.crash', {}, s.a1, 1500);
await sleep(1500);
const after = {};
for (const name of ['a2', 'a3', 'a4', 'b1']) after[name] = crashed.has(name) ? 'crashed' : await answer(s[name]);
console.log(`crash a1: ${Object.entries(after).map(([k, v]) => `${k} ${v}`).join(', ')}`);

// a1 is gone. One a.test tab alone in its process leaves room, so an agent tab
// there would join it if nothing kept it out.
const h = {};
h.d1 = await open('http://d.test/d1');
h.d1s = await attach(h.d1, 'd1');
const r3 = await renderers();
const agent = await agentTab('http://d.test/agent');
await sleep(1500);
const r4 = await renderers();
const agentId = await pageTarget('http://d.test/agent');
let agentLine = `agent tab ${agentId ? 'opened' : `missing (${agent.slice(0, 200)})`}, renderers +${r4 - r3}`;
if (agentId) {
  const sa = await attach(agentId, 'agent');
  await call('Page.crash', {}, sa, 1500);
  await sleep(1500);
  agentLine += `; crash agent: d1 ${crashed.has('d1') ? 'crashed' : await answer(h.d1s)}`;
}
h.d2 = await open('http://d.test/d2');
const r5 = await renderers();
console.log(`${agentLine}; a human d.test tab after it: renderers +${r5 - r4}`);

// Input lag in the tab in front while a same-site tab in the background keeps
// its main thread busy, in 50 ms tasks back to back, as a page syncing does.
const fresh = {};
fresh.c1 = await open('http://c.test/c1');
fresh.b2 = await open('http://b.test/b2');
fresh.c2 = await open('http://c.test/c2');
const busy = {};
for (const [name, t] of Object.entries(fresh)) busy[name] = await attach(t, name);
console.log(`renderers after c.test x2 and b.test x1 more: ${await renderers()}`);
const keyLag = async (sess) => {
  await call('Runtime.evaluate', { expression: "window.__lag = []; addEventListener('keydown', (e) => __lag.push(performance.now() - e.timeStamp))" }, sess);
  for (let i = 0; i < 30; i++) {
    await call('Input.dispatchKeyEvent', { type: 'rawKeyDown', key: 'a', code: 'KeyA', windowsVirtualKeyCode: 65 }, sess, 3000);
    await call('Input.dispatchKeyEvent', { type: 'keyUp', key: 'a', code: 'KeyA', windowsVirtualKeyCode: 65 }, sess, 3000);
    await sleep(70 + (i % 7) * 10);
  }
  const r = await call('Runtime.evaluate', { expression: 'JSON.stringify(__lag)', returnByValue: true }, sess, 10000);
  const lags = JSON.parse(r.result?.result?.value ?? '[]').sort((a, b) => a - b);
  const at = (q) => Math.round(lags[Math.min(lags.length - 1, Math.floor(q * lags.length))] ?? NaN);
  return `p50 ${at(0.5)} ms, p95 ${at(0.95)} ms, max ${Math.round(lags.at(-1) ?? NaN)} ms (${lags.length} keys)`;
};
console.log(`key lag in front c2, c1 idle: ${await keyLag(busy.c2)}`);
call('Runtime.evaluate', { expression: 'const ch = new MessageChannel(); ch.port1.onmessage = () => { const e = performance.now() + 50; while (performance.now() < e) {} ch.port2.postMessage(0); }; ch.port2.postMessage(0); 1' }, busy.c1, 100);
await sleep(500);
console.log(`key lag in front c2, c1 busy in the background: ${await keyLag(busy.c2)}`);
call('Runtime.evaluate', { expression: 'const e = Date.now() + 6000; while (Date.now() < e) {}' }, busy.c1, 100);
await sleep(300);
console.log(`c1 stuck for 6 s: c2 ${await answer(busy.c2)}, b2 ${await answer(busy.b2)}`);

ws.close();
quit();
server.close();
