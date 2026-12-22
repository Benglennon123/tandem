// Runs with `pnpm test`, on Node's own test runner.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { facts, memoryBars, memoryClaim, memorySentence, toHtml, toMarkdown, toPlain, type Bench } from './facts.ts';
import { llmsTxt } from './llms.ts';
import { versionOf } from './latest-release.ts';
import { faqPage, jsonLd } from './structured-data.ts';

const step = (mb: number, minMb: number, maxMb: number) => [{ tabs: 10, mb, minMb, maxMb }];
const bench = (rows: Record<string, ReturnType<typeof step>>, run: string | null = 'https://example.com/run'): Bench => ({
  run,
  browsers: Object.entries(rows).map(([browser, steps]) => ({ browser, version: '1', steps })),
});

test('memory uses the relief-off run when there is one', () => {
  const claim = memoryClaim(bench({ tandem: step(843, 822, 861), 'relief-off': step(957, 940, 969), chrome: step(1094, 1074, 1098) }));
  assert.deepEqual(claim, { percent: 13, tabs: 10, runner: true });
});

test('memory makes no claim when the runs overlap', () => {
  assert.equal(memoryClaim(bench({ tandem: step(1000, 900, 1100), chrome: step(1050, 1000, 1100) })), null);
  assert.equal(memoryClaim(undefined), null);
});

test('the memory chart has one cautious tandem bar, lightest first, and marks ties', () => {
  const bars = memoryBars(bench({ tandem: step(843, 822, 861), chrome: step(1094, 1074, 1098), brave: step(981, 964, 989), 'relief-off': step(957, 940, 969) }), 10);
  assert.deepEqual(bars.map((b) => [b.name, b.mb, b.tied]), [['tandem', 957, false], ['Brave', 981, true], ['Chrome', 1094, false]]);
  assert.deepEqual(memoryBars(undefined, 10), []);
});

test('the memory sentence says where it was measured', () => {
  assert.match(memorySentence({ percent: 15, tabs: 10, runner: true }), /15% less memory than Chrome at 10 tabs, on GitHub's macOS runner, with numbers from a real Mac to follow/);
  assert.doesNotMatch(memorySentence(null), /%/);
});

test('the small markdown renders three ways', () => {
  const text = 'Run `a<b` and see [benchmarks](/benchmarks).';
  assert.equal(toHtml(text), 'Run <code>a&lt;b</code> and see <a href="/benchmarks">benchmarks</a>.');
  assert.equal(toPlain(text), 'Run a<b and see benchmarks.');
  assert.equal(toPlain('Fast ([speed](/#speed)).'), 'Fast.');
  assert.equal(toMarkdown(text), 'Run `a<b` and see [benchmarks](https://tandem-browser.com/benchmarks).');
});

test('every fact sentence links to the site or the repo only', () => {
  for (const fact of facts({ percent: 15, tabs: 10, runner: true }, '0.2.6')) {
    for (const sentence of fact.answer) {
      for (const [, href] of sentence.matchAll(/\]\(([^)]+)\)/g)) assert.match(href, /^\/|^https:\/\/github\.com\/Benglennon123\/tandem/);
    }
  }
});

test('llms.txt has a title, a summary and links', () => {
  const text = llmsTxt({ percent: 15, tabs: 10, runner: true }, '0.2.6');
  assert.match(text, /^# tandem\n\n> tandem, a Mac browser that feels instant/);
  assert.match(text, /The latest release is 0\.2\.6\./);
  assert.match(text, /- \[Facts\]\(https:\/\/tandem-browser\.com\/facts\)/);
  assert.match(text, /hydro13\/tandem-browser/);
});

test('release versions come from v-tags', () => {
  assert.equal(versionOf({ tag_name: 'v0.2.6' }), '0.2.6');
  assert.equal(versionOf({ tag_name: 'nightly' }), undefined);
  assert.equal(versionOf(null), undefined);
});

test('the FAQ data is plain text and safe in HTML', () => {
  const data = faqPage([{ id: 'a', question: 'Q?', answer: ['See [this](/x).', '</script>'] }]);
  assert.match(jsonLd(data), /"text":"See this\. \\u003c\/script>"/);
});
