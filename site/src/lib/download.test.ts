// Runs with `pnpm test`, on Node's own test runner.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { startPath } from './download.ts';

const mac = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36';
const phone = 'Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15';

test('a Mac gets the start page and the download', () => {
  assert.equal(startPath(new URLSearchParams(), mac), '/start?download=1');
});

test('anything else gets the steps only', () => {
  assert.equal(startPath(new URLSearchParams('download=1'), phone), '/start');
  assert.equal(startPath(new URLSearchParams(), null), '/start');
});

test('campaign tags are kept', () => {
  assert.equal(startPath(new URLSearchParams('utm_source=reddit'), mac), '/start?utm_source=reddit&download=1');
});
