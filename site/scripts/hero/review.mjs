// Walks one of tandem's own pull requests on GitHub the way a reviewer does, in a headless
// Chrome over DevTools, signed out, with a real pointer: it hovers each thing, then clicks.
// It screenshots each stop for the hero's tour:
//   c        the conversation
//   hover-tab   the Files changed tab under the pointer
//   f        Files changed, after the click
//   hover-file  one file in the file tree under the pointer
//   j        that file, after the click
//   tall     the same, in a taller window, so its diff can scroll under the sticky bar
// Usage: node review.mjs <port> <pull request url> <out prefix> [light|dark] [file name]
// Writes <out prefix>-<stop>.png at 1067 x 684 CSS pixels and 2.4 device pixels each, so
// the page reads like one zoomed in a little, and <out prefix>.json: where each thing
// sits, in CSS pixels. page.py and HeroWindow.astro place everything from that file.
import { writeFileSync } from 'node:fs';
const [port, url, out, scheme = 'light', name = 'site_demo.rs'] = process.argv.slice(2);
// The window with its sidebar folded away is all page: 2560 x 1640 px, so 1067 x 684 here.
const W = 1067, H = 684, SCALE = 2.4;
/** How far the diff scrolls in the tour, in CSS pixels. */
const SCROLL = 360;
const target = await (await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: 'PUT' })).json();
const ws = new WebSocket(target.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let id = 0;
const waits = new Map();
ws.onmessage = (e) => {
  const m = JSON.parse(e.data);
  if (m.id && waits.has(m.id)) { waits.get(m.id)(m); waits.delete(m.id); }
};
const send = (method, params = {}) =>
  new Promise((r) => { const i = ++id; waits.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
const pause = (ms) => new Promise((r) => setTimeout(r, ms));
const run = async (expression) =>
  (await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true })).result?.result?.value;
const shot = async (stop, box) => {
  // A clip is measured from the top of the page, not of the window.
  const top = box ? await run('scrollY') : 0;
  const clip = box && { x: box[0], y: box[1] + top, width: box[2] - box[0], height: box[3] - box[1], scale: 1 };
  const s = await send('Page.captureScreenshot', { format: 'png', ...(clip ? { clip } : {}) });
  writeFileSync(`${out}-${stop}.png`, Buffer.from(s.result.data, 'base64'));
};
const size = (height) => send('Emulation.setDeviceMetricsOverride', { width: W, height, deviceScaleFactor: SCALE, mobile: false });
const box = async (el) => JSON.parse(await run(`(() => { const r = (${el}).getBoundingClientRect(); return JSON.stringify([r.left, r.top, r.right, r.bottom].map(Math.round)); })()`));
const mouse = (type, [x, y], more = {}) => send('Input.dispatchMouseEvent', { type, x, y, ...more });
const middle = (b) => [(b[0] + b[2]) / 2, (b[1] + b[3]) / 2];
const hover = async (b) => { await mouse('mouseMoved', middle(b)); await pause(500); };
const click = async (b) => {
  const down = { button: 'left', clickCount: 1 };
  await mouse('mousePressed', middle(b), down);
  await mouse('mouseReleased', middle(b), down);
};
// Past GitHub's signed-out bar, as if you had scrolled a little.
const settle = async () => {
  await run("window.scrollTo(0, Math.ceil(document.querySelector('header').getBoundingClientRect().bottom + scrollY) + 1)");
  await pause(800);
};

const tab = "[...document.querySelectorAll('a')].find((a) => /Files changed/.test(a.textContent))";
const file = `[...document.querySelectorAll('[role=treeitem][id^=file-tree-item-diff]')].find((t) => t.textContent.includes(${JSON.stringify(name)}))`;
// The bar that sticks to the top once you are in the files, and the left edge of the diffs.
const bar = `(() => { let e = document.elementFromPoint(${W / 2}, 6); while (e && !/sticky|fixed/.test(getComputedStyle(e).position)) e = e.parentElement; return e; })()`;
const diffs = `(() => { const edge = ${file}.closest('[role=tree]').getBoundingClientRect().right; let e = document.elementFromPoint(${W - 120}, ${H / 2}), hit = e;
  while (e && e.getBoundingClientRect().left > edge) { hit = e; e = e.parentElement; } return hit; })()`;

await size(H);
await send('Emulation.setEmulatedMedia', { features: [
  { name: 'prefers-color-scheme', value: scheme },
  { name: 'prefers-reduced-motion', value: 'reduce' },
] });
await send('Page.enable');
await send('Page.navigate', { url });
await pause(6000);
await settle();
const marks = { width: W, height: H, scale: SCALE, scroll: SCROLL };
marks.tab = await box(tab);
await shot('c');
await hover(marks.tab);
await shot('hover-tab', marks.tab);
await click(marks.tab);
await pause(6000);
await settle();
marks.file = await box(file);
await mouse('mouseMoved', [W - 200, H - 200]);
await pause(400);
await shot('f');
await hover(marks.file);
await shot('hover-file', marks.file);
await click(marks.file);
await pause(2500);
await mouse('mouseMoved', [W - 200, H - 200]);
await pause(400);
marks.bar = (await box(bar))[3];
marks.diffs = (await box(diffs))[0] - 2;
await shot('j');
await size(H + SCROLL);
await pause(2500);
await shot('tall');
writeFileSync(`${out}.json`, JSON.stringify(marks, null, 2) + '\n');
console.log(JSON.stringify(marks));
ws.close();
process.exit(0);
