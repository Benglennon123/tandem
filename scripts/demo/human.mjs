#!/usr/bin/env node
// The README demo's human: reviews a pull request while claude tests the app, then
// clicks claude's tab to watch. Run by scripts/demo/record.sh.
//
//   node scripts/demo/human.mjs <cursor.json>
//
// Each point goes to the instant driver first, which hands it to the chrome view
// under it, the handler a mouse reaches. A point over no chrome goes to the page
// through Chromium's DevTools (`Input.dispatchMouseEvent`), so hovers, clicks and
// scrolls are the page's own. Nothing moves the real pointer. Every point the pointer passes is written to <cursor.json> as
// `[epoch ms, x, y, down]` in window points, so the recording can draw a cursor.
//
// Waits for claude's tab to open, clicks Allow when claude asks before a commit,
// and ends once /tmp/tandem-demo/agent-done exists.
import { existsSync, writeFileSync } from 'node:fs';
import net from 'node:net';

const DIR = '/tmp/tandem-demo';
const DEVTOOLS = 'http://127.0.0.1:9333';
const WINDOW = (process.env.DEMO_SIZE || '1280x800').split('x').map(Number);
// The page sheet's inset from the window's right and bottom edges, in points.
const INSET = 8;

const out = process.argv[2];
if (!out) {
  console.error('usage: human.mjs <cursor.json>');
  process.exit(2);
}
const track = [];
let at = [WINDOW[0] * 0.62, WINDOW[1] * 0.42];
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const log = (...a) => console.error('human:', ...a);

// One connection to the driver, as it takes one client.
const driver = await new Promise((resolve, reject) => {
  const s = net.connect(`${DIR}/driver.sock`, () => resolve(s));
  s.once('error', reject);
});
let pending = [];
let buffered = '';
driver.on('data', (d) => {
  buffered += d;
  let i;
  while ((i = buffered.indexOf('\n')) >= 0) {
    const line = buffered.slice(0, i);
    buffered = buffered.slice(i + 1);
    pending.shift()?.(line);
  }
});
function act(line) {
  return new Promise((resolve) => {
    pending.push(resolve);
    driver.write(line + '\n');
  });
}

// DevTools on the human's tab.
async function targets() {
  return (await fetch(`${DEVTOOLS}/json/list`)).json();
}
const tab = (await targets()).find((t) => t.type === 'page' && t.url.includes('github.com'));
if (!tab) throw new Error('no GitHub tab');
const ws = new WebSocket(tab.webSocketDebuggerUrl);
await new Promise((r) => ws.addEventListener('open', r, { once: true }));
let nextId = 1;
const waiting = new Map();
ws.addEventListener('message', (e) => {
  const msg = JSON.parse(e.data);
  if (msg.id && waiting.has(msg.id)) {
    waiting.get(msg.id)(msg);
    waiting.delete(msg.id);
  }
});
function cdp(method, params = {}) {
  const id = nextId++;
  ws.send(JSON.stringify({ id, method, params }));
  return new Promise((r) => waiting.set(id, r));
}
async function evaluate(expression) {
  const r = await cdp('Runtime.evaluate', { expression, returnByValue: true });
  return r.result?.result?.value;
}

// Where the page's viewport sits in the window.
async function pageOrigin() {
  const [w, h] = await evaluate('[innerWidth, innerHeight]');
  return [WINDOW[0] - INSET - w, WINDOW[1] - INSET - h];
}
let origin = await pageOrigin();
// Whether the GitHub page is the one on screen, so points off the chrome land on it.
let onGitHub = true;

// The chrome takes the point if it is over the chrome. Otherwise it is over the page.
async function send(type, [x, y]) {
  const reply = await act(`${type} ${x.toFixed(1)} ${y.toFixed(1)}`);
  if (!reply.startsWith('err') || !onGitHub) return;
  const page = { x: x - origin[0], y: y - origin[1] };
  const kind = { move: 'mouseMoved', down: 'mousePressed', up: 'mouseReleased' }[type];
  await cdp('Input.dispatchMouseEvent', { type: kind, ...page, button: type === 'move' ? 'none' : 'left', clickCount: type === 'move' ? 0 : 1 });
}

function mark(down = false) {
  track.push([Date.now(), +at[0].toFixed(1), +at[1].toFixed(1), down]);
}

// Glides to `to` over `ms` on an eased curve, sending moves on the way.
async function glide(to, ms) {
  const from = at;
  const steps = Math.max(2, Math.round(ms / 16));
  for (let i = 1; i <= steps; i++) {
    const t = i / steps;
    const e = t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
    // A slight arc, as a hand moves.
    const lift = Math.sin(Math.PI * t) * Math.min(40, Math.hypot(to[0] - from[0], to[1] - from[1]) * 0.08);
    at = [from[0] + (to[0] - from[0]) * e, from[1] + (to[1] - from[1]) * e - lift];
    mark();
    await send('move', at);
    await sleep(16);
  }
}

async function click() {
  mark(true);
  await send('down', at);
  await sleep(90);
  await send('up', at);
  mark(false);
}

async function scroll(dy, notches = 4) {
  for (let i = 0; i < notches; i++) {
    await cdp('Input.dispatchMouseEvent', { type: 'mouseWheel', x: at[0] - origin[0], y: at[1] - origin[1], deltaX: 0, deltaY: dy / notches });
    mark();
    await sleep(70);
  }
}

// The middle of the first element matching `selector`, in window points.
async function centre(selector) {
  const r = await evaluate(`(() => { const e = document.querySelector(${JSON.stringify(selector)}); if (!e) return null; const b = e.getBoundingClientRect(); return [b.x + b.width / 2, b.y + b.height / 2]; })()`);
  return r && [origin[0] + r[0], origin[1] + r[1]];
}

async function agentTab() {
  return (await targets()).some((t) => t.type === 'page' && t.url.includes(':3000'));
}

// Hold still while the prompt is typed in the terminal.
mark();
while (!(await agentTab())) {
  mark();
  await sleep(100);
}
log('claude opened its tab');
await sleep(400);

// Back to the review: open the changed files and read down them.
const files = await centre('a[href$="/files"], a[href*="/files"]');
if (files) {
  await glide(files, 700);
  await sleep(250);
  await click();
  await sleep(1400);
  origin = await pageOrigin();
}
await glide([origin[0] + 380, origin[1] + 320], 600);
await sleep(500);
await scroll(360);
await sleep(1100);
await glide([at[0] + 120, at[1] + 60], 500);
await scroll(300);
await sleep(1200);

// Check on claude: its row in the sidebar.
const where = await act('where :3000');
const m = where.match(/ at ([\d.]+) ([\d.]+)/);
if (m) {
  await glide([+m[1] - 30, +m[2]], 900);
  await sleep(350);
  await click();
  onGitHub = false;
  log('selected claude\'s tab');
} else {
  log('no row for claude:', where);
}
await glide([at[0] + 280, at[1] + 140], 700);

// Watch, and allow each step claude asks about, until it is done.
for (let i = 0; i < 1200 && !existsSync(`${DIR}/agent-done`); i++) {
  const ask = (await act('where allow')).match(/ at ([\d.]+) ([\d.]+)/);
  if (ask) {
    await sleep(900);
    await glide([+ask[1], +ask[2]], 800);
    await sleep(300);
    await click();
    log('allowed');
    await sleep(300);
    await glide([at[0] - 260, at[1] + 90], 700);
    continue;
  }
  mark();
  await sleep(150);
}
await sleep(2500);
mark();
writeFileSync(out, JSON.stringify(track));
driver.end();
ws.close();
log('done');
