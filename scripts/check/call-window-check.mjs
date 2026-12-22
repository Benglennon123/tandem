// A call's own picture in picture window, checked in a background launch.
//
//   node scripts/check/call-window-check.mjs <tandem-shell.app>
//
// Serves a page that works as Google Meet does: it uses a capture source, sets the
// `enterpictureinpicture` media session handler, and moves its tiles and a mute
// button into the window it opens with `documentPictureInPicture.requestWindow()`.
// The capture is Chromium's own fake one, so macOS asks for nothing. The instant
// driver switches tabs and DevTools looks at the page. The human's windows may cover
// tandem's, so Chromium is told that a covered page is not a hidden one.
import http from 'node:http';
import net from 'node:net';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const app = process.argv[2] && path.resolve(process.argv[2]);
if (!app) {
  console.error('usage: node scripts/check/call-window-check.mjs <tandem-shell.app>');
  process.exit(2);
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const call = `<!doctype html><title>call</title><body style="margin:0;height:100vh;background:#ddd">
<div id="home"><div id="tiles" style="height:200px;background:#357">tiles <button id="mute">mute</button></div></div>
<script>
  const log = window.events = [];
  window.state = { muted: false, frames: 0, sized: 0 };
  const tiles = document.getElementById('tiles');
  document.getElementById('mute').onclick = () => { state.muted = !state.muted; };
  const tick = () => { state.frames++; requestAnimationFrame(tick); };
  tick();
  new ResizeObserver(() => { state.sized++; }).observe(tiles);
  const popOut = async (why) => {
    log.push(why);
    try {
      const w = await documentPictureInPicture.requestWindow({ width: 360, height: 420 });
      w.document.body.style.margin = '0';
      w.document.body.append(tiles);
      w.addEventListener('pagehide', () => { log.push('pagehide'); document.getElementById('home').append(tiles); });
    } catch (e) { log.push(e.name + ': ' + e.message); }
  };
  window.join = async (handler) => {
    window.stream = await navigator.mediaDevices.getUserMedia.call(navigator.mediaDevices, { video: {
      mandatory: { chromeMediaSource: 'desktop', chromeMediaSourceId: 'screen:-3:0' } } });
    if (handler) navigator.mediaSession.setActionHandler('enterpictureinpicture', (d) => handler === 'lazy' ? log.push('lazy') : popOut('auto ' + d.enterPictureInPictureReason));
    return stream.getVideoTracks().length;
  };
</script>`;
const server = http.createServer((req, res) => {
  res.writeHead(200, { 'content-type': 'text/html' });
  res.end(req.url.startsWith('/call') ? call : '<!doctype html><title>other</title><p>other');
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const site = `http://127.0.0.1:${server.address().port}`;

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'tandem-call-'));
fs.mkdirSync(`${dir}/profile`);
fs.writeFileSync(`${dir}/profile/permissions.json`, JSON.stringify({ version: 1, sites: { [site]: { screen_share: 'allow' } } }));
const port = 9300 + Math.floor(Math.random() * 500);
const logFile = `${dir}/app.log`;
const args = ['-g', '-n', '-a', app, '--stdout', logFile, '--stderr', logFile];
for (const e of [
  `TANDEM_PROFILE=${dir}/profile`, `TANDEM_SOCKET=${dir}/t.sock`, `TANDEM_CEF_CACHE=${dir}/cef`,
  'TANDEM_LAUNCH_BACKGROUND=1', `TANDEM_INSTANT_DRIVER=${dir}/driver.sock`, 'TANDEM_TELEMETRY=off', 'NO_COLOR=1',
  `TANDEM_CHROMIUM_SWITCHES=--remote-debugging-port=${port} --remote-allow-origins=* --disable-backgrounding-occluded-windows`,
  ...(process.env.TANDEM_PROBE_DIR ? [`TANDEM_PROBE_DIR=${process.env.TANDEM_PROBE_DIR}`] : []),
]) args.push('--env', e);
args.push('--args', `${site}/call`);
const shell = `${app}/Contents/MacOS/tandem-shell`;
const running = () => {
  try { return execFileSync('pgrep', ['-f', `^${shell}`]).toString().trim().split('\n'); } catch { return []; }
};
// The human may have this same build open. Only the one launched here is ours to quit.
const theirs = new Set(running());
execFileSync('open', args);
let pid = '';
for (let i = 0; i < 100 && !pid; i++) {
  await sleep(100);
  pid = running().find((p) => !theirs.has(p)) || '';
}
// SIGTERM, then SIGKILL after 15 s, as scripts/dev/launch-test.sh does.
const quit = () => {
  if (!pid) return false;
  try { execFileSync('kill', ['-TERM', pid]); } catch { return false; }
  for (let i = 0; i < 150; i++) {
    try { execFileSync('kill', ['-0', pid], { stdio: 'ignore' }); } catch { return true; }
    execFileSync('sleep', ['0.1']);
  }
  try { execFileSync('kill', ['-KILL', pid]); } catch {}
  return false;
};
let failed = 0;
const check = (what, ok, seen) => {
  if (!ok) failed++;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${ok ? '' : `: ${JSON.stringify(seen)}`}`);
};

try {
  if (!pid) throw new Error('tandem did not start');
  const base = `http://127.0.0.1:${port}`;
  const targets = async () => (await fetch(`${base}/json/list`)).json();
  let target;
  for (let i = 0; i < 200 && !target; i++) {
    await sleep(100);
    try { target = (await targets()).find((t) => t.url === `${site}/call`); } catch {}
  }
  if (!target) throw new Error('the call page did not load');
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((r) => ws.addEventListener('open', r));
  let id = 0;
  const waits = new Map();
  ws.addEventListener('message', (m) => {
    const msg = JSON.parse(m.data);
    waits.get(msg.id)?.(msg);
    waits.delete(msg.id);
  });
  const run = (expression, userGesture = false) => new Promise((r, no) => {
    const i = ++id;
    const t = setTimeout(() => no(new Error(`no answer: ${expression}`)), 8000);
    waits.set(i, (msg) => { clearTimeout(t); r(msg.result?.exceptionDetails ? msg.result.exceptionDetails : msg.result?.result?.value); });
    ws.send(JSON.stringify({ id: i, method: 'Runtime.evaluate', params: { expression, userGesture, awaitPromise: true, returnByValue: true } }));
  });

  const driver = net.connect(`${dir}/driver.sock`);
  await new Promise((r, no) => { driver.on('connect', r); driver.on('error', no); });
  let reply;
  driver.on('data', (d) => reply?.(d.toString().trim()));
  const act = async (line) => {
    const said = await new Promise((r) => { reply = r; driver.write(`${line}\n`); });
    if (!said.startsWith('ok')) throw new Error(`${line}: ${said}`);
    await sleep(1500);
  };
  const seen = () => run(`(() => { const w = documentPictureInPicture.window; return {
    open: !!w, width: w && w.innerWidth, height: w && w.innerHeight, shown: w && w.document.visibilityState,
    mute: !!(w && w.document.getElementById('mute')), page: document.visibilityState, home: !!document.querySelector('#home #tiles'),
    size: [innerWidth, innerHeight], ...state, log: events.splice(0) }; })()`);
  const logged = (text) => fs.readFileSync(logFile, 'utf8').split(text).length - 1;

  await act('open');
  await act(`type ${site}/other`);
  await act('return');
  await act('select /call');

  // Not in a call yet: nothing floats.
  await act('select /other');
  let s = await seen();
  check('a page with no call floats nothing', !s.open && !s.log.length, s);
  await act('select /call');

  check('joined', (await run('join(true)')) === 1);
  await sleep(500);
  const before = await seen();
  await act('select /other');
  s = await seen();
  check('leaving the call opens its window', s.open && s.log[0] === 'auto contentoccluded' && s.log.length === 1, s);
  check('at the size it asked for', s.width === 360 && s.height === 420, s);
  check('with its buttons, on screen', s.mute && s.shown === 'visible', s);
  check('the page keeps its own size', String(s.size) === String(before.size), [s.size, before.size]);
  await run(`documentPictureInPicture.window.document.getElementById('mute').click()`);
  await sleep(500);
  const later = await seen();
  check('mute reaches the call', later.muted, later);
  check('the page keeps drawing', later.frames - s.frames > 5, [s.frames, later.frames]);
  await act('select /call');
  s = await seen();
  check('going back closes it and the page has its tiles', !s.open && s.home && s.log.includes('pagehide'), s);
  check('the page is on screen', s.page === 'visible', s);

  // Another app comes in front, then tandem again.
  await act('away');
  s = await seen();
  check('leaving tandem opens it too', s.open && s.mute && s.log.length === 1 && s.log[0] === 'auto contentoccluded', s);
  await act('here');
  s = await seen();
  check('coming back closes it, with the page whole on screen',
    !s.open && s.home && s.page === 'visible' && String(s.size) === String(before.size), s);

  await run(`popOut('asked')`, true);
  await sleep(1000);
  s = await seen();
  check('the page opens its window from a click', s.open && s.log.length === 1 && s.shown === 'visible', s);
  await act('select /other');
  await act('select /call');
  s = await seen();
  check('that one stays as you leave and return', s.open && !s.log.length && s.page === 'visible', s);
  await run(`popOut('again')`, true);
  await sleep(1000);
  s = await seen();
  check('a second takes its place', s.open && s.log.includes('pagehide'), s);
  await run('documentPictureInPicture.window.close()');
  await sleep(1000);
  s = await seen();
  check('the page closes it', !s.open && s.home, s);
  await run(`popOut('no click')`);
  s = await seen();
  check('a page cannot open one without a click', !s.open && s.log.some((l) => l.startsWith('NotAllowedError')), s);

  await run('stream.getTracks().forEach((t) => t.stop()); join("lazy")');
  await sleep(500);
  await act('select /other');
  await sleep(1500);
  s = await seen();
  check('a handler that opens nothing floats the whole page', logged('floating the page') === 1 && s.size[0] < before.size[0], s);
  await act('select /call');

  await run('join(true)');
  await act('select /other');
  s = await seen();
  check('and the next one opens again', s.open, s);
  await run('location.reload()');
  await sleep(1500);
  s = await seen();
  check('loading a new page closes its window', !s.open, s);
  check('every window made was closed', logged('picture in picture window created') === logged('picture in picture window closed'),
    [logged('picture in picture window created'), logged('picture in picture window closed')]);

  await act('select /call');
  await run('join(true)');
  await act('select /other');
  check('open while tandem quits', (await seen()).open);
  ws.close();
} catch (error) {
  failed++;
  console.error(`error: ${error.message}`);
}
if (!quit()) { failed++; console.error('tandem did not quit cleanly'); }
server.close();
if (failed) console.error(`log: ${logFile}`);
else fs.rmSync(dir, { recursive: true, force: true });
process.exit(failed ? 1 : 0);
