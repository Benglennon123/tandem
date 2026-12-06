// A minimal MCP client over stdio, for the fingerprint comparison. It starts a server,
// completes the handshake, lists tools and calls them. Needs Node 22.
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';

export async function connectMcp(command, args, env = {}, { log } = {}) {
  const child = spawn(command, args, { env: { ...process.env, ...env }, stdio: ['pipe', 'pipe', 'pipe'] });
  const pending = new Map();
  let nextId = 1;
  let stderr = '';
  child.stderr.on('data', (d) => {
    stderr = (stderr + d.toString()).slice(-8000);
    if (log) log(d.toString());
  });
  const lines = createInterface({ input: child.stdout });
  lines.on('line', (line) => {
    let msg;
    try { msg = JSON.parse(line); } catch (e) { return; }
    if (msg.id !== undefined && pending.has(msg.id)) {
      const { resolve, reject, timer } = pending.get(msg.id);
      pending.delete(msg.id);
      clearTimeout(timer);
      if (msg.error) reject(new Error(`${msg.error.message} ${JSON.stringify(msg.error.data ?? '')}`));
      else resolve(msg.result);
    }
  });
  const exited = new Promise((r) => child.on('exit', r));
  exited.then(() => {
    for (const { reject, timer } of pending.values()) {
      clearTimeout(timer);
      reject(new Error(`${command} exited: ${stderr.slice(-2000)}`));
    }
    pending.clear();
  });
  const send = (msg) => child.stdin.write(`${JSON.stringify(msg)}\n`);
  const request = (method, params, ms = 120000) => new Promise((resolve, reject) => {
    const id = nextId++;
    // Cleared on the answer, so a finished run does not wait out its timeouts.
    const timer = setTimeout(() => {
      if (pending.delete(id)) reject(new Error(`${method} took over ${ms} ms`));
    }, ms);
    pending.set(id, { resolve, reject, timer });
    send({ jsonrpc: '2.0', id, method, params });
  });
  await request('initialize', {
    protocolVersion: '2025-06-18',
    capabilities: {},
    clientInfo: { name: 'fingerprint-compare', version: '1' },
  }, 300000);
  send({ jsonrpc: '2.0', method: 'notifications/initialized' });
  return {
    child,
    async tools() { return (await request('tools/list', {})).tools; },
    async call(name, args, ms) {
      const result = await request('tools/call', { name, arguments: args }, ms);
      const text = (result.content || []).filter((c) => c.type === 'text').map((c) => c.text).join('\n');
      if (result.isError) throw new Error(`${name}: ${text.slice(0, 2000)}`);
      return text;
    },
    async close() {
      child.stdin.end();
      let timer;
      const done = await Promise.race([exited.then(() => true), new Promise((r) => { timer = setTimeout(() => r(false), 5000); })]);
      clearTimeout(timer);
      if (!done) child.kill('SIGTERM');
    },
  };
}
