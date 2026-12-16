// Runs with `pnpm test`, on Node's own test runner.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { memoryClaim, memorySentence, type Bench } from './memory.ts';

const row = (browser: string, mb: number, minMb: number, maxMb: number) => ({
  browser,
  runs: 3,
  steps: [{ tabs: 10, mb, minMb, maxMb }],
});

const bench = (browsers: Bench['browsers'], run: string | null = 'https://example.com/run'): Bench => ({
  date: '2026-12-16',
  run,
  browsers,
});

test('relief off stands in for tandem when it was measured', () => {
  const claim = memoryClaim(bench([row('tandem', 843, 822, 861), row('relief-off', 957, 940, 969), row('chrome', 1094, 1074, 1098)]));
  assert.equal(claim?.less, 13);
  assert.equal(claim?.reliefOff, true);
});

test('tandem as shipped is used when there is no relief-off row', () => {
  const claim = memoryClaim(bench([row('tandem', 843, 822, 861), row('chrome', 1094, 1074, 1098)]));
  assert.equal(claim?.less, 23);
  assert.equal(claim?.reliefOff, false);
});

test('no claim when the runs overlap', () => {
  const claim = memoryClaim(bench([row('tandem', 1000, 950, 1080), row('chrome', 1050, 1070, 1100)]));
  assert.equal(claim?.less, 0);
  assert.equal(memorySentence(claim), null);
});

test('no claim without Chrome or data', () => {
  assert.equal(memoryClaim(undefined), null);
  assert.equal(memoryClaim(bench([row('tandem', 843, 822, 861)])), null);
});

test('the sentence says where the numbers came from', () => {
  const runner = memoryClaim(bench([row('tandem', 843, 822, 861), row('chrome', 1094, 1074, 1098)]));
  assert.match(memorySentence(runner) ?? '', /GitHub's macOS runner, with numbers from a real Mac to follow/);
  const mac = memoryClaim(bench([row('tandem', 843, 822, 861), row('chrome', 1094, 1074, 1098)], null));
  assert.match(memorySentence(mac) ?? '', /on a Mac\.$/);
});
