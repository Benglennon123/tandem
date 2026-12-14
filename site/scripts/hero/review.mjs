// Walks one of tandem's own pull requests on GitHub the way a reviewer does, in a headless
// Chrome over DevTools, signed out, and screenshots each stop for the hero's tour:
//   c  the conversation        f  Files changed, after a click on its tab
//   j  one file, after a click on it in the file tree
//   e  the same file with more lines, after a click on its expander
// Usage: node review.mjs <port> <pull request url> <out prefix> [light|dark]
// Writes <out prefix>-<stop>.png at 860 x 670 CSS pixels and 2.4 device pixels each, so
// the page reads like one zoomed in a little. It prints where each click lands, in CSS
// pixels: HeroWindow.astro's pointer uses those, so check them after a new capture.
import { writeFileSync } from 'node:fs';
const [port, url, out, scheme = 'light'] = process.argv.slice(2);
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
const shot = async (stop) => {
  const s = await send('Page.captureScreenshot', { format: 'png' });
  writeFileSync(`${out}-${stop}.png`, Buffer.from(s.result.data, 'base64'));
};
const where = (el) => run(`(() => { const r = ${el}.getBoundingClientRect(); return [r.left, r.top, r.right, r.bottom].map(Math.round).join(' '); })()`);
// Past GitHub's signed-out bar, as if you had scrolled a little.
const settle = async () => { await run('window.scrollTo(0, 56)'); await pause(800); };

const tab = "[...document.querySelectorAll('a')].find((a) => /Files changed/.test(a.textContent))";
const file = "[...document.querySelectorAll('[role=treeitem][id^=file-tree-item-diff]')][1]";
const more = `[...document.querySelectorAll('a,button')].filter((a) => /Expand (Down|all)/.test(a.getAttribute('aria-label') || ''))
  .find((a) => { const r = a.getBoundingClientRect(); return r.top > 150 && r.top < 600; })`;

await send('Emulation.setDeviceMetricsOverride', { width: 860, height: 670, deviceScaleFactor: 2.4, mobile: false });
await send('Emulation.setEmulatedMedia', { features: [
  { name: 'prefers-color-scheme', value: scheme },
  { name: 'prefers-reduced-motion', value: 'reduce' },
] });
await send('Page.enable');
await send('Page.navigate', { url });
await pause(6000);
await settle();
console.log('Files changed tab:', await where(tab));
await shot('c');
await run(`${tab}.click()`);
await pause(6000);
await settle();
console.log('file in the tree:', await where(file));
await shot('f');
await run(`(${file}.querySelector('a') ?? ${file}).click()`);
await pause(2500);
console.log('expander:', await where(more));
await shot('j');
await run(`${more}.click()`);
await pause(2500);
await shot('e');
ws.close();
process.exit(0);
