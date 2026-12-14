// Screenshots one page in a headless Chrome over DevTools, at 2x, for the hero's tabs.
// Usage: node capture.mjs <port> <url> <out.png> <width> <height> [light|dark] [js] [scale] [wait ms]
// <js> runs in the page before the shot, to close pop-ups, and its value is printed.
// <scale> is device pixels per CSS pixel, 2 unless given. capture.sh drives it.
import { writeFileSync } from 'node:fs';
const [port, url, out, w, h, scheme = 'light', js = '', scale = '2', wait = '6000'] = process.argv.slice(2);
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
await send('Emulation.setDeviceMetricsOverride', { width: +w, height: +h, deviceScaleFactor: +scale, mobile: false });
await send('Emulation.setEmulatedMedia', { features: [
  { name: 'prefers-color-scheme', value: scheme },
  { name: 'prefers-reduced-motion', value: 'reduce' },
] });
await send('Page.enable');
await send('Page.navigate', { url });
await pause(+wait);
if (js) {
  const r = await send('Runtime.evaluate', { expression: js, awaitPromise: true });
  if (r.result?.exceptionDetails) throw new Error(r.result.exceptionDetails.text);
  if (r.result?.result?.value !== undefined) console.log(r.result.result.value);
  await pause(1500);
}
const shot = await send('Page.captureScreenshot', { format: 'png' });
writeFileSync(out, Buffer.from(shot.result.data, 'base64'));
ws.close();
process.exit(0);
