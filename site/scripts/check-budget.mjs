// Fails the build when the home page's first view grows past the budget.
// Counts the HTML and every file it pulls in (styles, scripts, fonts), gzipped as served.
// PostHog is left out: it loads after the page is idle, from another host.
import { readFileSync, existsSync } from 'node:fs';
import { gzipSync } from 'node:zlib';
import { join } from 'node:path';

const BUDGET = 50 * 1024;
const roots = ['.vercel/output/static', 'dist/client', 'dist'];
const root = roots.find((r) => existsSync(join(r, 'index.html')));
if (!root) {
  console.error('No built index.html. Run `pnpm build` first.');
  process.exit(1);
}

const gz = (buf) => gzipSync(buf, { level: 9 }).length;
const html = readFileSync(join(root, 'index.html'));
const text = html.toString();

// Local files referenced from attributes or CSS url(...).
const refs = new Set();
for (const m of text.matchAll(/(?:href|src)="(\/[^"#?]+)"|url\(["']?(\/[^"')]+)["']?\)/g)) {
  const path = m[1] ?? m[2];
  if (/\.(css|js|mjs|woff2?)$/.test(path)) refs.add(path);
}

const rows = [['index.html', gz(html)]];
for (const ref of refs) {
  const file = readFileSync(join(root, ref));
  // Fonts are already compressed, so count them as they are.
  rows.push([ref, ref.endsWith('.woff2') ? file.length : gz(file)]);
}

const total = rows.reduce((sum, [, size]) => sum + size, 0);
const kb = (n) => `${(n / 1024).toFixed(1)} KB`;
for (const [name, size] of rows) console.log(`${kb(size).padStart(9)}  ${name}`);
console.log(`${kb(total).padStart(9)}  total, budget ${kb(BUDGET)}`);
if (total > BUDGET) {
  console.error('Over budget. Cut something before adding more.');
  process.exit(1);
}
