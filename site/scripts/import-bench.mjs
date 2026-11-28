// Copies the numbers the site shows out of a `just mem-bench` results file.
// Usage: pnpm bench:import [path/to/results.json]
// With no path it takes the newest file in ../target/membench/.
// Writes src/data/membench.json, which the Performance section reads.
import { readFileSync, readdirSync, writeFileSync, mkdirSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const site = join(dirname(fileURLToPath(import.meta.url)), '..');
const dir = join(site, '..', 'target', 'membench');

function newest() {
  const files = readdirSync(dir).filter((f) => f.endsWith('.json')).sort();
  if (files.length === 0) throw new Error(`no results in ${dir}, run just mem-bench first`);
  return join(dir, files[files.length - 1]);
}

const source = process.argv[2] ?? newest();
const results = JSON.parse(readFileSync(source, 'utf8'));
const mb = (bytes) => Math.round(bytes / (1024 * 1024));

const browsers = results.summaries.map((s) => ({
  browser: s.browser,
  version: s.version,
  runs: s.runs,
  settledMb: mb(s.settled),
  minMb: mb(s.settled_min),
  maxMb: mb(s.settled_max),
  peakMb: mb(s.peak),
  renderers: s.renderers,
}));

if (!browsers.some((b) => b.browser === 'tandem')) throw new Error('results have no tandem run');
if (browsers.length < 2) throw new Error('results compare no other browser');
if (results.failures?.length) console.warn(`warning: ${results.failures.length} failed runs`, results.failures);

const out = {
  date: new Date(results.started * 1000).toISOString().slice(0, 10),
  machine: results.machine,
  pages: results.pages.length,
  settleSecs: results.settle_secs,
  browsers,
};

mkdirSync(join(site, 'src', 'data'), { recursive: true });
writeFileSync(join(site, 'src', 'data', 'membench.json'), `${JSON.stringify(out, null, 2)}\n`);
console.log(`wrote src/data/membench.json from ${source}`);
for (const b of browsers) console.log(`  ${b.browser} ${b.version}: ${b.settledMb} MB (${b.minMb} to ${b.maxMb})`);
