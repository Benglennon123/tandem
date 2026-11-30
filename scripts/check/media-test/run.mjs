// Drives a running tandem through the DevTools protocol and runs the media cases.
// scripts/check/media-test.sh launches the app and calls this. No npm packages: it
// uses Node's built-in fetch, WebSocket and http.
//
//   node run.mjs --port N [--suite local|drm|sites|all] [--only TEXT] [--require codecs] [--json FILE]
//
// Exits 1 if any case failed. A case that needs codecs on a build without them
// is a known gap, not a failure, unless --require codecs is passed.
import { createServer } from 'node:http';
import { readFile, writeFile } from 'node:fs/promises';
import { extname, join, normalize } from 'node:path';
import { fileURLToPath } from 'node:url';
import { CASES, CODEC_TYPES } from './cases.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const timeout = (p, ms, what) => Promise.race([p, sleep(ms).then(() => { throw new Error(`${what} timed out`); })]);

function parseArgs(argv) {
  const args = { suite: 'local', only: null, require: [], json: null, port: null };
  for (let i = 0; i < argv.length; i += 2) {
    const [flag, value] = [argv[i], argv[i + 1]];
    if (flag === '--port') args.port = Number(value);
    else if (flag === '--suite') args.suite = value;
    else if (flag === '--only') args.only = value.toLowerCase();
    else if (flag === '--require') args.require = value.split(',').filter(Boolean);
    else if (flag === '--json') args.json = value;
    else throw new Error(`unknown argument: ${flag}`);
  }
  if (!args.port) throw new Error('--port is required');
  return args;
}

// Serves harness.html, harness.js and fixtures/ on localhost, a secure context.
async function serve() {
  const types = { '.html': 'text/html', '.js': 'text/javascript', '.mp4': 'video/mp4', '.m4a': 'audio/mp4',
    '.webm': 'video/webm', '.mp3': 'audio/mpeg', '.flac': 'audio/flac' };
  const server = createServer(async (req, res) => {
    const path = normalize(decodeURIComponent(new URL(req.url, 'http://x').pathname)).replace(/^(\.\.[/\\])+/, '');
    try {
      const body = await readFile(join(here, path));
      res.writeHead(200, { 'content-type': types[extname(path)] || 'application/octet-stream' });
      res.end(body);
    } catch {
      res.writeHead(404).end();
    }
  });
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  return { server, origin: `http://localhost:${server.address().port}` };
}

// One DevTools session on the app's first page.
async function connect(port) {
  const targets = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
  const page = targets.find((t) => t.type === 'page');
  if (!page) throw new Error('no page target');
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = () => j(new Error('DevTools connection failed')); });
  let id = 0;
  const pending = new Map();
  ws.onmessage = (e) => {
    const m = JSON.parse(e.data);
    if (pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); }
  };
  const send = (method, params = {}) => new Promise((r) => {
    id += 1;
    pending.set(id, r);
    ws.send(JSON.stringify({ id, method, params }));
  });
  const evaluate = async (expression, ms) => {
    const r = await timeout(send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true, userGesture: true }), ms, 'page script');
    if (r.result?.exceptionDetails) throw new Error(r.result.exceptionDetails.exception?.description?.split('\n')[0] || 'page script threw');
    return r.result?.result?.value;
  };
  const navigate = async (url, settleMs) => {
    await timeout(send('Page.navigate', { url }), 20000, 'navigation').catch(() => {});
    await sleep(settleMs);
  };
  // The window sits behind the human's work. Some players wait for focus to play.
  await send('Emulation.setFocusEmulationEnabled', { enabled: true });
  return { ws, evaluate, navigate };
}

async function openHarness(page, origin) {
  await page.navigate(`${origin}/harness.html`, 500);
  for (let i = 0; i < 40; i++) {
    if (await page.evaluate('!!window.mediaTest', 2000).catch(() => false)) return;
    await sleep(250);
  }
  throw new Error('the harness page did not load');
}

async function runCase(page, origin, c) {
  if (c.url) {
    await page.navigate(c.url, 12000);
    return page.evaluate(await readFile(join(here, 'probe.js'), 'utf8'), 30000);
  }
  await openHarness(page, origin);
  const [fn, ...args] = c.call;
  const url = (a) => (typeof a === 'string' && a.startsWith('/fixtures/') ? origin + a : a);
  return page.evaluate(`window.mediaTest.${fn}(...${JSON.stringify(args.map(url))})`, 200000);
}

function verdict(c, result, build, required) {
  if (result.ok) return 'pass';
  const missing = c.needs.filter((n) => n === 'codecs' && !build.codecs);
  if (missing.length && !missing.some((n) => required.includes(n))) return 'gap';
  return 'fail';
}

function detail(r) {
  const parts = [];
  if (r.played !== undefined) parts.push(`played ${r.played}s`);
  if (r.frames) parts.push(`${r.frames} frames`);
  if (r.width) parts.push(`${r.width}px wide`);
  if (r.codecs) parts.push(r.codecs);
  if (r.waited) parts.push(`after ${r.waited}`);
  if (r.error) parts.push(r.error);
  return parts.join(', ');
}

async function main() {
  const args = parseArgs(process.argv.slice(2));
  const cases = CASES.filter((c) => (args.suite === 'all' || c.suite === args.suite)
    && (!args.only || c.name.toLowerCase().includes(args.only)));
  if (!cases.length) throw new Error('no cases match');
  const { server, origin } = await serve();
  const page = await connect(args.port);

  await openHarness(page, origin);
  const support = await page.evaluate(`window.mediaTest.support(${JSON.stringify(Object.values(CODEC_TYPES))})`, 5000);
  const build = { codecs: Object.values(support).every((s) => s.mse) };
  console.log(`build: proprietary codecs ${build.codecs ? 'on' : 'off'} (H.264 ${support[CODEC_TYPES.H264].mse}, AAC ${support[CODEC_TYPES.AAC].mse})`);
  if (args.require.includes('codecs') && !build.codecs) console.log('  --require codecs: this build has none, so codec cases fail');

  const results = [];
  for (const c of cases) {
    let result;
    // Real sites vary from run to run, so a site case gets a second try.
    for (let attempt = 0; attempt < (c.url ? 2 : 1) && !result?.ok; attempt++) {
      try {
        result = (await runCase(page, origin, c)) || { ok: false, error: 'no result' };
      } catch (e) {
        result = { ok: false, error: e.message };
      }
    }
    const v = verdict(c, result, build, args.require);
    results.push({ suite: c.suite, name: c.name, verdict: v, ...result });
    console.log(`${v.toUpperCase().padEnd(5)} ${c.suite.padEnd(6)} ${c.name.padEnd(45)} ${detail(result)}`);
  }

  const count = (v) => results.filter((r) => r.verdict === v).length;
  console.log(`\n${count('pass')} passed, ${count('fail')} failed, ${count('gap')} known gaps (need codecs)`);
  if (args.json) await writeFile(args.json, JSON.stringify({ build, support, results }, null, 2));
  page.ws.close();
  server.close();
  return count('fail') ? 1 : 0;
}

main().then((code) => process.exit(code), (e) => { console.error(`media test: ${e.message}`); process.exit(2); });
