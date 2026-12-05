// Runs with `pnpm test`, on Node's own test runner.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { formatStars } from './stars.ts';

test('small counts are exact', () => {
  assert.equal(formatStars(0), '0');
  assert.equal(formatStars(999), '999');
});

test('thousands round down to one decimal, then to whole thousands', () => {
  assert.equal(formatStars(1000), '1k');
  assert.equal(formatStars(1290), '1.2k');
  assert.equal(formatStars(9999), '9.9k');
  assert.equal(formatStars(89_700), '89k');
});
