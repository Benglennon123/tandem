// Copies the numbers the site shows out of a `just mem-bench` results file.
// Usage: pnpm bench:import [path/to/results.json] [run URL]
// With no path it takes the newest file in ../target/membench/. Give the run URL for a
// result from the membench workflow on GitHub's runner, so the site links the run.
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
const run = process.argv[3] ?? null;
// A quick run is kept only from GitHub's runner, where the workflow makes one.
if (results.mode !== 'session' && !run) throw new Error(`${source} is not a session, run just mem-bench without --quick, or give the workflow run URL`);
const mb = (bytes) => Math.round(bytes / (1024 * 1024));
const point = (m) => ({ tabs: m.tabs, mb: mb(m.median), minMb: mb(m.min), maxMb: mb(m.max) });
const away = (m) => ({ ...point(m), minutes: Number(m.label.match(/\d+/)[0]) });

const browsers = results.summaries.map((s) => {
  const steps = s.marks.filter((m) => !m.label.startsWith('idle'));
  const idle = s.marks.filter((m) => m.label.startsWith('idle'));
  return {
    browser: s.browser,
    version: s.version,
    runs: s.runs,
    steps: steps.map(point),
    idle: idle.map(away),
    viewport: s.viewport ? { width: s.viewport[0], height: s.viewport[1] } : null,
    peakMb: mb(s.peak),
    renderers: s.renderers,
  };
});

if (!browsers.some((b) => b.browser === 'tandem')) throw new Error('results have no tandem run');
if (browsers.length < 2) throw new Error('results compare no other browser');
if (browsers.some((b) => b.runs < 3)) console.warn('warning: fewer than 3 runs for some browser');
const areas = browsers.filter((b) => b.viewport).map((b) => b.viewport.width * b.viewport.height);
if (areas.length && Math.max(...areas) > Math.min(...areas) * 1.05) console.warn('warning: page viewports differ by more than 5%, the page says so');
if (results.failures?.length) console.warn(`warning: ${results.failures.length} failed runs`, results.failures);

const out = {
  date: new Date(results.started * 1000).toISOString().slice(0, 10),
  run,
  machine: results.machine,
  fixtures: results.fixtures,
  pages: results.pages.length,
  dwellSecs: results.dwell_ms / 1000,
  holdSecs: results.hold_secs,
  idleMinutes: results.idle_secs.map((secs) => Math.round(secs / 60)),
  browsers,
};

mkdirSync(join(site, 'src', 'data'), { recursive: true });
writeFileSync(join(site, 'src', 'data', 'membench.json'), `${JSON.stringify(out, null, 2)}\n`);
console.log(`wrote src/data/membench.json from ${source}`);
for (const b of browsers) {
  const at = b.steps.map((p) => `${p.tabs} tabs ${p.mb} MB`).join(', ');
  const idle = b.idle.map((p) => `, ${p.minutes} min idle ${p.mb} MB`).join('');
  console.log(`  ${b.browser} ${b.version}: ${at}${idle}`);
}
