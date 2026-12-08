// What sharing a renderer between a site's tabs costs, in a background launch.
//
//   node scripts/check/renderer-share-check.mjs <tandem-shell.app> ["<switches>"]
//
// Opens three tabs on one site and one on another through a local proxy, so the
// names are real sites and not localhost, then counts renderers, crashes the first
// tab and sees which tabs went with it, and busies a fresh tab's main thread and
// times how long the site's other tabs and the other site take to answer. The
// second argument goes to TANDEM_CHROMIUM_SWITCHES, such as "--process-per-site".
// Tabs open first and DevTools attaches after, as Chromium's process reuse skips a
// process with DevTools attached. See
// docs/research/instant-everything/renderer-per-site.md.
import http from 'node:http';
import { execFileSync } from 'node:child_process';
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
  'TANDEM_LAUNCH_BACKGROUND=1', 'TANDEM_TELEMETRY=off', 'NO_COLOR=1',
  `TANDEM_CHROMIUM_SWITCHES=--remote-debugging-port=${port} --remote-allow-origins=* --proxy-server=http://${proxy} --proxy-bypass-list=<-loopback> ${extra}`,
];
const logFile = `${dir}/app.log`;
const args = ['-g', '-j', '-n', '-a', app, '--stdout', logFile, '--stderr', logFile];
for (const e of env) args.push('--env', e);
args.push('--args', 'http://a.test/0');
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
  try { if ((await getJSON('/json/list')).some((t) => t.url.startsWith('http://a.test/0'))) break; } catch {}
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

console.log(`switches: ${extra || '(none)'}`);
const r0 = await renderers();
const tabs = {};
for (const name of ['a1', 'a2', 'a3']) tabs[name] = await open(`http://a.test/${name}`);
tabs.b1 = await open('http://b.test/b1');
const r1 = await renderers();
console.log(`renderers: ${r0} with the first tab, ${r1} after a.test x3 and b.test x1`);

const s = {};
for (const [name, t] of Object.entries(tabs)) s[name] = await attach(t, name);
await call('Page.crash', {}, s.a1, 1500);
await sleep(1500);
const after = {};
for (const name of ['a2', 'a3', 'b1']) after[name] = crashed.has(name) ? 'crashed' : await answer(s[name]);
console.log(`crash a1: ${Object.entries(after).map(([k, v]) => `${k} ${v}`).join(', ')}`);

const fresh = {};
for (const name of ['c1', 'c2']) fresh[name] = await open(`http://c.test/${name}`);
fresh.b2 = await open('http://b.test/b2');
const busy = {};
for (const [name, t] of Object.entries(fresh)) busy[name] = await attach(t, name);
console.log(`renderers after c.test x2 and b.test x1 more: ${await renderers()}`);
call('Runtime.evaluate', { expression: 'const e = Date.now() + 6000; while (Date.now() < e) {}' }, busy.c1, 100);
await sleep(300);
console.log(`c1 busy for 6 s: c2 ${await answer(busy.c2)}, b2 ${await answer(busy.b2)}`);

ws.close();
quit();
server.close();
