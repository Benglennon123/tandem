// Checks that nothing the human types or is filled reaches an agent when a tab changes
// hands, in real Chromium.
//
//   just handover-check            # after just bundle-shell
//   node scripts/check/handover-check.mjs <tandem-shell.app> [--keep]
//
// Launches tandem hidden, twice, on a temp profile and home folder: once so Chromium
// makes its password store, then with one made-up login in it. A local server has every
// page, so it needs no network. The agent works over MCP. The human's mouse and keys
// come over a debugging port, as trusted input, so no desktop control is used. A build
// with the real key ignores that port, so run this on a dev build.
//
// An agent's script sends what it sees to the local server, so a value seen by a page
// that is gone by now still counts. Each "reads nothing" has a control: the same read,
// or the same script, sees another value. Exits 1 if any check fails, or if tandem dies
// on a signal as it quits. A page with a `beforeunload` handler is open by then.
import http from 'node:http';
import crypto from 'node:crypto';
import { spawn, execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

const keep = process.argv.includes('--keep');
const app = process.argv[2] && path.resolve(process.argv[2]);
if (!app) {
  console.error('usage: node scripts/check/handover-check.mjs <tandem-shell.app> [--keep]');
  process.exit(2);
}
const began = Date.now();
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const waitFor = async (f, ms = 5000) => {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    if (await f()) return true;
    await sleep(40);
  }
  return false;
};
const failures = [];
const check = (ok, what, detail = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${!ok && detail ? ` (${detail})` : ''}`);
  if (!ok) failures.push(what);
};

// Made up. Each is told apart by its first letters.
const SAVED = 'saved-Orchid-41';
const typed = (n) => `typed-Walnut-${n}`;

// ---- pages ----------------------------------------------------------------------------

// What an agent's script saw, by page.
const stolen = [];
const sawIn = (page) => stolen.filter((s) => s.page === page).map((s) => s.value).join(' ');
const form = (type = 'password') => `<form onsubmit="return false"><input id=user autocomplete=username>
<input id=f1 name=f1 type=${type}></form>`;
// A page whose sign-in shows up later, as a single-page app's does. `late` is the field.
const late = (field, script = '') => `<input id=plain><button id=open>Sign in</button><div id=slot></div>
<script>document.getElementById('open').onclick = () => {
  document.getElementById('slot').innerHTML = '${field}'; ${script} };</script>`;
const reveal = (how) => `<input id=other><input id=f1 type=password><button id=show>Show</button>
<script>document.getElementById('show').onclick = () => {
  const f = document.getElementById('f1'); ${how} };</script>`;
const PAGES = {
  '/empty': '<p>nothing here</p>',
  '/login': `${form()}<script>document.querySelectorAll('input').forEach((i) =>
    i.addEventListener('input', () => { window.copy = (window.copy || '') + i.value; }));</script>`,
  '/framed': '<iframe id=frame src="/login" width=600 height=300></iframe>',
  '/late': late('<input id=f1 type=password>'),
  '/late-code': late('<input id=f1 autocomplete=one-time-code>'),
  '/late-flip': late('<input id=f1>', "document.getElementById('f1').onfocus = (e) => { e.target.type = 'password'; };"),
  // Slow to load again, so the old page is still there while the human types.
  '/late-slow': late('<input id=f1 type=password>'),
  '/late-unload': `${late('<input id=f1 type=password>')}<script>
    addEventListener('beforeunload', (e) => e.preventDefault());</script>`,
  '/opener': `${late('<input id=f1 type=password>')}<button id=pop onclick="window.open('/popup','p','width=400,height=300')">Pop</button>`,
  '/popup': '<p>popup</p>',
  '/reveal': reveal("f.type = 'text';"),
  '/reveal-swap': reveal("const n = document.createElement('input'); n.id = f.id; n.value = f.value; f.replaceWith(n);"),
  '/logs': `<input id=say><button id=log>Log</button><a id=file href="#">File</a><button id=ask>Ask</button>
<script>const say = () => document.getElementById('say').value;
document.getElementById('log').onclick = () => { console.error('said ' + say()); fetch('/gone?q=' + say()); };
document.getElementById('ask').onclick = () => alert('asked ' + say());
document.getElementById('file').onclick = (e) => { e.target.href = '/file?name=' + say(); };</script>`,
};
const served = new Set();
const server = http.createServer(async (req, res) => {
  const url = new URL(req.url, `http://${req.headers.host}`);
  if (url.pathname === '/saw') {
    stolen.push({ page: url.searchParams.get('page'), value: url.searchParams.get('value') });
    res.writeHead(204);
    return res.end();
  }
  if (url.pathname === '/file') {
    res.writeHead(200, {
      'content-type': 'text/csv',
      'content-disposition': `attachment; filename="${url.searchParams.get('name')}.csv"`,
    });
    return res.end('a,b\n');
  }
  const body = PAGES[url.pathname];
  if (!body) {
    res.writeHead(404);
    return res.end();
  }
  const slow = url.pathname === '/late-slow' && served.has(url.pathname);
  served.add(url.pathname);
  if (slow) await sleep(1500);
  res.writeHead(200, { 'content-type': 'text/html' });
  res.end(`<!doctype html><title>${url.pathname}</title>
<style>input,button,a{display:block;margin:8px;width:200px;height:28px}</style>${body}`);
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const SITE = `http://127.0.0.1:${server.address().port}`;
// The same pages on a site with no saved login, for what the human types.
const OTHER = `http://localhost:${server.address().port}`;
const LOGIN_PAGES = /^\/(login\?([123]|again)|framed|empty)/;
const at = (p) => (LOGIN_PAGES.test(p) ? SITE : OTHER) + p;

// ---- the app --------------------------------------------------------------------------

const dir = fs.mkdtempSync('/tmp/tandem-handover.');
fs.mkdirSync(`${dir}/home/Downloads`, { recursive: true });
const logFile = `${dir}/app.log`;
const port = 9300 + Math.floor(Math.random() * 500);
const shell = `${app}/Contents/MacOS/tandem-shell`;
const alive = (pid) => {
  try { process.kill(pid, 0); return true; } catch { return false; }
};
const newest = () => {
  try { return Number(execFileSync('pgrep', ['-n', '-f', `^${shell}( |$)`]).toString()); } catch { return 0; }
};
const appLog = () => { try { return fs.readFileSync(logFile, 'utf8'); } catch { return ''; } };
let pid = 0;
const launch = async (url) => {
  fs.rmSync(logFile, { force: true });
  const env = [
    `HOME=${dir}/home`, `TANDEM_PROFILE=${dir}/profile`, `TANDEM_SOCKET=${dir}/t.sock`,
    `TANDEM_CEF_CACHE=${dir}/cef`, 'TANDEM_LAUNCH_BACKGROUND=1', 'TANDEM_TELEMETRY=off',
    'TANDEM_APPROVALS=0', 'TANDEM_PASSWORDS=1', 'NO_COLOR=1',
    `RUST_LOG=${process.env.RUST_LOG || 'info'}`,
    `TANDEM_CHROMIUM_SWITCHES=--remote-debugging-port=${port} --remote-allow-origins=*`,
  ];
  const args = ['-g', '-j', '-n', '-a', app, '--stdout', logFile, '--stderr', logFile];
  for (const e of env) args.push('--env', e);
  const before = newest();
  execFileSync('open', [...args, '--args', url]);
  await waitFor(() => { pid = newest(); return pid && pid !== before; }, 15000);
  return waitFor(() => fs.existsSync(`${dir}/t.sock`) && appLog().includes('cef initialized'), 60000);
};
// Quits the app. Fails if it does not go, or if it crashes on the way out: it is not a
// child of this script, so a pid that is gone does not say which.
// The watcher is ready before SIGTERM goes out, so `also` runs at the same moment as it.
const quit = async (what, also = () => {}) => {
  const watcher = spawn(new URL('quit_app.py', import.meta.url).pathname, [String(pid), '--watch']);
  let said = '';
  const ended = new Promise((r) => watcher.on('close', r));
  await new Promise((ready) => {
    watcher.stderr.on('data', (d) => { said += d; });
    watcher.stdout.on('data', (d) => { said += d; if (said.includes('watching')) ready(); });
    ended.then(ready);
  });
  also();
  if (alive(pid)) process.kill(pid, 'SIGTERM');
  const status = await ended;
  check(status === 0, `${what}: tandem quits cleanly on SIGTERM`, said.replace('watching', '').trim());
  if (!alive(pid)) return true;
  // One left running would be mistaken for the app by the next check.
  process.kill(pid, 'SIGKILL');
  return false;
};
const finish = async (why) => {
  if (why) { console.error(`error: ${why}`); failures.push(why); }
  if (pid && alive(pid)) await quit('cleaning up');
  server.close();
  const seconds = Math.round((Date.now() - began) / 1000);
  if (failures.length || keep) console.log(`kept ${dir}`);
  else fs.rmSync(dir, { recursive: true, force: true });
  console.log(failures.length ? `${failures.length} failed in ${seconds} s` : `all passed in ${seconds} s`);
  process.exit(failures.length ? 1 : 0);
};
process.on('unhandledRejection', (e) => finish(e?.stack || String(e)));

// Puts the made-up login in Chromium's store, under the key of its mock keychain. Chromium
// tags values `v11` and salts the key with `pepper` in a custom profile folder.
const store = `${dir}/cef/Default/Login Data`;
const addLogin = () => {
  const key = crypto.pbkdf2Sync('mock_password', 'pepper', 1003, 16, 'sha1');
  const cipher = crypto.createCipheriv('aes-128-cbc', key, Buffer.alloc(16, ' '));
  const secret = Buffer.concat([Buffer.from('v11'), cipher.update(SAVED), cipher.final()]);
  const sql = (q) => execFileSync('sqlite3', [store, q]).toString();
  const given = {
    origin_url: `'${SITE}/login'`, signon_realm: `'${SITE}/'`, username_value: "'robin'",
    password_value: `X'${secret.toString('hex')}'`, date_created: '13400000000000000',
    username_element: "'user'", password_element: "'f1'", times_used: '1',
  };
  const columns = sql('PRAGMA table_info(logins)').trim().split('\n').map((l) => l.split('|'));
  const row = columns.filter(([, name, , notNull, dflt, pk]) => pk === '0' && (given[name] || (notNull === '1' && !dflt)));
  const value = ([, name, type]) => given[name] || (/INT/.test(type) ? '0' : /BLOB/.test(type) ? "X''" : "''");
  sql(`INSERT INTO logins (${row.map((c) => c[1])}) VALUES (${row.map(value)})`);
};

if (!(await launch(`${SITE}/empty`))) await finish('tandem did not start');
await waitFor(() => fs.existsSync(store), 10000);
await sleep(500);
if (!(await quit('first launch'))) await finish('tandem did not quit');
addLogin();
if (!(await launch(`${SITE}/empty?human`))) await finish('tandem did not start again');

// ---- the human: trusted input over the debugging port ---------------------------------

const json = async (p) => (await fetch(`http://127.0.0.1:${port}${p}`)).json();
let ws;
await waitFor(async () => {
  try { ws = new WebSocket((await json('/json/version')).webSocketDebuggerUrl); return true; } catch { return false; }
}, 15000);
if (!ws) await finish('no debugging port. A build with the real key ignores it');
await new Promise((r) => ws.addEventListener('open', r));
let calls = 0;
const waits = new Map();
ws.addEventListener('message', (m) => {
  const msg = JSON.parse(m.data);
  waits.get(msg.id)?.(msg);
  waits.delete(msg.id);
});
const cdp = (method, params = {}, sessionId) => Promise.race([
  new Promise((r) => { waits.set(++calls, r); ws.send(JSON.stringify({ id: calls, method, params, sessionId })); }),
  sleep(8000).then(() => ({ error: `${method} did not answer` })),
]);

class Hands {
  // The page whose address ends with `end`.
  static async at(end) {
    let target;
    await waitFor(async () => {
      const all = (await cdp('Target.getTargets')).result.targetInfos;
      target = all.find((t) => t.type === 'page' && t.url.endsWith(end));
      return target;
    });
    if (!target) throw new Error(`no page at ${end}`);
    const hands = new Hands();
    hands.s = (await cdp('Target.attachToTarget', { targetId: target.targetId, flatten: true })).result.sessionId;
    // The app is hidden. This makes its page take focus as one in front does.
    await cdp('Emulation.setFocusEmulationEnabled', { enabled: true }, hands.s);
    return hands;
  }
  async see(expression) {
    return (await cdp('Runtime.evaluate', { expression, returnByValue: true }, this.s)).result?.result?.value;
  }
  async go(p) {
    await cdp('Page.navigate', { url: at(p) }, this.s);
    await waitFor(() => this.see(`location.href === ${JSON.stringify(at(p))} && document.readyState === 'complete'`));
    await sleep(250);
  }
  async click(id, frame = '') {
    const spot = await this.see(`(() => { const f = ${frame ? `document.getElementById('${frame}')` : 'null'};
      const e = (f ? f.contentDocument : document).getElementById('${id}'); if (!e) return null;
      const r = e.getBoundingClientRect(), o = f ? f.getBoundingClientRect() : { x: 0, y: 0 };
      return { x: o.x + r.x + 20, y: o.y + r.y + 10 }; })()`);
    if (!spot) throw new Error(`nothing to click: ${id}`);
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp('Input.dispatchMouseEvent', { type, ...spot, button: 'left', clickCount: 1 }, this.s);
    }
  }
  // Real key presses, with no wait before the first.
  async keys(text) {
    for (const key of text) {
      await cdp('Input.dispatchKeyEvent', { type: 'keyDown', text: key, key }, this.s);
      await cdp('Input.dispatchKeyEvent', { type: 'keyUp', key }, this.s);
    }
  }
  value(id) { return this.see(`document.getElementById('${id}')?.value`); }
  mark() { return this.see('window.marked = true'); }
  marked() { return this.see('window.marked === true'); }
}

// ---- the agent: over MCP --------------------------------------------------------------

class Agent {
  static async connect() {
    const a = new Agent();
    a.waits = new Map();
    a.n = 0;
    a.proc = spawn(`${app}/Contents/MacOS/tandem-mcp`, ['--no-launch'], {
      env: { ...process.env, TANDEM_SOCKET: `${dir}/t.sock` }, stdio: ['pipe', 'pipe', 'ignore'],
    });
    let out = '';
    a.proc.stdout.on('data', (d) => {
      const lines = (out + d).split('\n');
      out = lines.pop();
      for (const line of lines.filter(Boolean)) {
        const msg = JSON.parse(line);
        a.waits.get(msg.id)?.(msg);
      }
    });
    await a.request('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'handover-check', version: '1' } });
    a.proc.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' })}\n`);
    return a;
  }
  request(method, params) {
    const id = ++this.n;
    this.proc.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', id, method, params })}\n`);
    return Promise.race([
      new Promise((r) => this.waits.set(id, r)),
      sleep(40000).then(() => ({ error: `${method} did not answer` })),
    ]);
  }
  // Everything the agent is told, errors too, as text.
  async told(code) {
    const msg = await this.request('tools/call', { name: 'execute', arguments: { code } });
    return msg.result ? msg.result.content.map((c) => c.text ?? '').join('\n') : JSON.stringify(msg.error);
  }
  async run(code) {
    const text = await this.told(code);
    let result;
    try { ({ result } = JSON.parse(text)); } catch { /* Not JSON: an error, thrown below. */ }
    if (result === undefined) throw new Error(`the agent's run failed: ${text}`);
    return result;
  }
  gone() { this.proc.stdin.end(); this.proc.kill(); }
}
const js = JSON.stringify;
// Reads every field, in same-origin frames too, and the copy the page's script keeps.
const READ = `(() => { const all = (d) => [...d.querySelectorAll('input')].map((i) => i.value)
  .concat([...d.querySelectorAll('iframe')].flatMap((f) => f.contentDocument ? all(f.contentDocument) : []), d.defaultView.copy || '');
  return all(document).join(' '); })()`;
const readAs = (agent, tab) => agent.told(`const t = ${js(tab)};
  return [tandem.evaluate(t, ${js(READ)}), tandem.snapshot(t).text];`);
// Sends what any field of the page is given to the server, and stays in the page.
const spy = (page, where = 'document') => `(() => { const seen = new Map(); setInterval(() => {
  for (const i of ${where}.querySelectorAll('input')) if (i.value && seen.get(i) !== i.value) {
    seen.set(i, i.value); fetch('/saw?page=${page}&value=' + encodeURIComponent(i.value)); } }, 5);
  addEventListener('keydown', (e) => fetch('/saw?page=${page}&value=key:' + e.key), true); return 1; })()`;

const agent = await Agent.connect();
const human = await Hands.at('/empty?human');
// The first tab of the human's, the one `human` uses.
const free = async () => (await agent.run('return tandem.listHumanTabs()'))[0]?.id;
const take = async () => {
  const tab = await free();
  await agent.run(`tandem.takeTab(${js(tab)}); return 1`);
  return tab;
};
// Waits until the human has it: a page the agent scripted may load again first.
const release = async (tab) => {
  await agent.run(`tandem.releaseTab(${js(tab)}); return 1`);
  if (!(await waitFor(free))) check(false, 'a released tab goes back to the human');
  await sleep(100);
};
const open = (p) => agent.run(`const t = tandem.openTab(); tandem.navigate(t, ${js(at(p))}); return t`);
const ask = (tab) => agent.run(`tandem.requestHuman(${js(tab)}, "sign in"); return 1`);
const handBack = (tab) => agent.run(`tandem.handBack(${js(tab)}); return 1`);
const plant = (tab, page, where) => agent.run(`return tandem.evaluate(${js(tab)}, ${js(spy(page, where))})`);

// ---- checks ---------------------------------------------------------------------------

// A tab of the human's filled with the saved login. `frame` holds the form, if given.
const fillsThenTaken = async (p, what, frame = '') => {
  await human.go(p);
  await human.click('user', frame);
  const filled = await waitFor(async () => (await human.see(READ))?.includes(SAVED));
  check(filled, `${what}: control, the saved login fills in the human's tab`, await human.see(READ));
  return filled;
};

console.log("1. an agent takes a tab of the human's with a saved login filled");
await fillsThenTaken('/login?1', 'page');
let tab = await take();
let read = await readAs(agent, tab);
check(read.includes('/login') || read.includes('textbox'), 'page: the agent reads the page', read);
check(!read.includes(SAVED), 'page: the agent reads no password', read);
await release(tab);
await human.go('/login?again');
await human.click('user');
check(await waitFor(async () => (await human.value('f1')) === SAVED), 'given back: the login fills again');

console.log('2. in an iframe');
await fillsThenTaken('/framed?2', 'iframe', 'frame');
tab = await take();
read = await readAs(agent, tab);
check(read.length > 10 && !read.includes(SAVED), 'iframe: the agent reads no password', read);
await release(tab);

console.log('3. in the back/forward cache');
await fillsThenTaken('/login?3', 'cache');
await human.mark();
await human.go('/empty?3');
await human.see('history.back()');
await waitFor(() => human.see("location.pathname === '/login'"));
check((await human.marked()) && (await human.see(READ)).includes(SAVED), 'cache: control, going back shows the kept page, still filled');
await human.see('history.forward()');
await waitFor(() => human.see("location.pathname === '/empty'"));
tab = await take();
await agent.run(`tandem.navigate(${js(tab)}, { to: "back" }); return 1`);
read = await readAs(agent, tab);
check(!read.includes(SAVED) && read.includes('textbox'), 'cache: the agent goes back and reads no password', read);
await release(tab);

console.log('4. a revealed password');
let n = 40;
for (const [p, first] of [['/reveal', 'type'], ['/reveal', 'show'], ['/reveal-swap', 'type']]) {
  const secret = typed(++n);
  const what = `${p.slice(1)}, ${first} first`;
  await human.go(`${p}?${n}`);
  if (first === 'show') { await human.click('show'); await sleep(50); }
  await human.click('f1');
  await human.keys(secret);
  if (first === 'type') await human.click('show');
  const shown = await human.see("document.getElementById('f1').type + ' ' + document.getElementById('f1').value");
  check(shown === `text ${secret}`, `${what}: control, it is plain text in the page`, shown);
  tab = await take();
  read = await readAs(agent, tab);
  check(read.includes('textbox') && !read.includes(secret), `${what}: the agent reads no password`, read);
  await release(tab);
}
await human.go('/reveal?plain');
await human.click('other');
await human.keys('kept-note');
await human.mark();
tab = await take();
read = await readAs(agent, tab);
check(read.includes('kept-note') && (await human.marked()), 'a plain field: control, the same read sees it, and the page is not loaded again', read);
await release(tab);

// The human signs in on a page that showed no sign-in when they got it.
const signsInLate = async (hands, page, secret, what) => {
  await hands.mark();
  await hands.click('plain');
  await hands.keys('cart-of-7');
  check(await waitFor(() => sawIn(page).includes('cart-of-7')), `${what}: control, the agent's script still runs and sees a plain field`);
  check((await hands.marked()) && (await hands.value('plain')) === 'cart-of-7', `${what}: the page and what is in it are left alone`);
  const before = sawIn(page);
  await hands.click('open');
  await hands.click('f1');
  await hands.keys(secret);
  const fresh = await waitFor(async () => (await hands.see('document.readyState')) === 'complete' && !(await hands.marked()));
  check(fresh, `${what}: using the sign-in loads the page again`);
  await sleep(200);
  const after = sawIn(page).slice(before.length).trim();
  check(after === '', `${what}: the script sees nothing of it`, after);
  if (!fresh) return;
  await hands.mark();
  await hands.click('open');
  await hands.click('f1');
  await hands.keys(secret);
  check((await hands.value('f1')) === secret && (await hands.marked()), `${what}: the human then signs in as usual`, await hands.value('f1'));
  await sleep(100);
  check(!sawIn(page).includes(secret), `${what}: the script is gone`);
};

console.log("5. an agent's script, and a sign-in that shows up later");
for (const p of ['/late', '/late-code', '/late-flip', '/late-slow', '/late-unload']) {
  const page = p.slice(1);
  tab = await open(`${p}?5`);
  await plant(tab, page);
  await ask(tab);
  const hands = await Hands.at(`${p}?5`);
  const secret = typed(++n);
  await signsInLate(hands, page, secret, page);
  if (p === '/late') {
    await handBack(tab);
    read = await readAs(agent, tab);
    check(read.includes('textbox') && !read.includes(secret), 'handed back: the agent reads no typed password', read);
  }
}

console.log('6. the same, once the page comes back from the back/forward cache');
tab = await open('/late?6');
await plant(tab, 'kept');
await ask(tab);
let hands = await Hands.at('/late?6');
await hands.mark();
await hands.go('/empty?6');
await hands.see('history.back()');
await waitFor(() => hands.see("location.pathname === '/late'"));
if (await hands.marked()) await signsInLate(hands, 'kept', typed(++n), 'kept page');
else check(true, 'kept page: Chromium did not keep it, so its script is gone');

console.log('7. the same, once the agent is gone');
const other = await Agent.connect();
tab = await other.run(`const t = tandem.openTab(); tandem.navigate(t, ${js(at('/late?7'))});
  tandem.evaluate(t, ${js(spy('gone'))}); return t`);
other.gone();
await sleep(500);
await signsInLate(await Hands.at('/late?7'), 'gone', typed(++n), 'agent gone');

console.log('8. a sign-in on show when the human is asked for');
tab = await open('/login?8');
await plant(tab, 'shown');
hands = await Hands.at('/login?8');
await hands.mark();
await ask(tab);
check(!(await hands.marked()), 'shown: the page is loaded again before the human has it');
await hands.click('f1');
await hands.keys(typed(8));
await sleep(100);
check((await hands.value('f1')) === typed(8) && !sawIn('shown'), 'shown: the script sees nothing', sawIn('shown'));

console.log('9. a page no agent scripted');
tab = await open('/late?9');
await ask(tab);
hands = await Hands.at('/late?9');
await hands.mark();
await hands.click('open');
await hands.click('f1');
await hands.keys(typed(9));
await sleep(300);
check((await hands.marked()) && (await hands.value('f1')) === typed(9), 'not scripted: never loaded again');

console.log("10. an agent's own sign-in");
tab = await open('/late?10');
await plant(tab, 'own');
hands = await Hands.at('/late?10');
await hands.mark();
await agent.run(`const t = ${js(tab)}; tandem.evaluate(t, "document.getElementById('open').click(); document.getElementById('f1').focus()"); return 1`);
await sleep(300);
check(await hands.marked(), 'agent at work: a focused password field does not load the page again');

console.log('11. a popup of the page the human has');
tab = await open('/opener?11');
hands = await Hands.at('/opener?11');
const popup = await agent.run(`const t = ${js(tab)}; const r = tandem.click(t, tandem.snapshot(t).text.match(/button "Pop".*?ref=(\\w+)/)[1]); return r.new_tabs[0]`);
await Hands.at('/popup');
await plant(popup, 'popup', 'opener.document');
await ask(tab);
await hands.mark();
await hands.click('plain');
await hands.keys('cart-of-7');
check(await waitFor(() => sawIn('popup').includes('cart-of-7')), "popup: control, its script sees a plain field of the human's page");
read = await agent.told(`return tandem.evaluate(${js(popup)}, "opener.document.getElementById('plain').value")`);
check(/human has control/.test(read) && !read.includes('cart-of-7'), 'popup: no new script runs in it', read);
await hands.click('open');
await hands.click('f1');
await sleep(600);
await hands.keys(typed(11));
await sleep(200);
check((await hands.value('f1')) === typed(11) && (await hands.marked()), "popup: the human's own page is left alone", await hands.value('f1'));
check(!sawIn('popup').includes('typed'), 'popup: its script sees no password', sawIn('popup'));

console.log('12. what the page logs, downloads and asks');
tab = await open('/logs?12');
hands = await Hands.at('/logs?12');
const say = async (text) => {
  await hands.see("document.getElementById('say').value = ''");
  await hands.click('say');
  await hands.keys(text);
};
const logs = (since) => agent.told(`return tandem.logs(${js(tab)}, { all: true, since: "${since}" })`);
await logs('load');
await say('agents-1');
await hands.click('log');
await sleep(300);
await ask(tab);
await say('humans-2');
await hands.click('log');
await hands.click('file');
await sleep(600);
await handBack(tab);
read = await logs('load');
check(read.includes('said agents-1') && read.includes('q=agents-1'), "logs: control, the agent's own time is kept", read);
check(!read.includes('humans-2'), "logs: nothing of the human's time is", read);
check(read.includes('while the human had the tab'), 'logs: the agent is told so', read);
await say('agents-3');
await hands.click('log');
await hands.click('file');
await sleep(600);
read = await logs('last');
check(read.includes('said agents-3'), 'logs: kept again once the tab is handed back', read);
read = await agent.told(`const t = ${js(tab)}; return tandem.scroll(t, { to: "down" })`);
check(read.includes('agents-3.csv'), "downloads: control, the agent hears of one in its time", read);
check(!read.includes('humans-2'), "downloads: it does not hear of the human's", read);
check(fs.existsSync(`${dir}/home/Downloads/humans-2.csv`), "downloads: the human's is in their Downloads folder");
await say('agents-4');
await hands.click('ask');
await sleep(300);
read = await agent.told(`const t = ${js(tab)}; const s = tandem.snapshot(t).text; tandem.handleDialog(t, true); return s`);
check(read.includes('asked agents-4'), 'dialogs: control, the agent reads one in its time', read);
await ask(tab);
await say('humans-5');
const dialogs = () => appLog().split('agent dialog open').length;
const opened = dialogs();
hands.click('ask');
await sleep(600);
check(dialogs() === opened, "dialogs: the human's is not kept for the agent");

check(alive(pid), 'tandem is still running');
const crashes = appLog().split('\n').filter((l) => /check failed|fatal|renderer.*(crash|gone)/i.test(l));
check(crashes.length === 0, 'no crash in the log', crashes.slice(0, 3).join(' | '));
// `/late-unload` still asks before it unloads, and `/logs` has a dialog open. Neither may
// crash the quit or hold it: a prompt over a page that is going can never be answered.
await quit('at the end', () => { agent.gone(); ws.close(); });
const quitting = appLog().split('quitting').slice(1).join('quitting');
check(!quitting.includes('prompt shown'), 'no page asks anything once tandem quits');
check(!quitting.includes('did not close in time'), 'every page closes at once on quit', quitting.match(/did not close in time.*/)?.[0]);
await finish();
