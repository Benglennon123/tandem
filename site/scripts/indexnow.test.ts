// Runs with `pnpm test`, on Node's own test runner.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { origin } from '../src/lib/facts.ts';
import { sitemap } from '../src/lib/sitemap.ts';
import { changed, isLive, key } from './indexnow.ts';

const dates = { '/': '2026-12-22', '/facts': '2026-12-22', '/agents': '2026-12-02' };

test('only the newest pages are sent, unless all are asked for', () => {
  assert.deepEqual(changed(dates), ['/', '/facts']);
  assert.deepEqual(changed(dates, true), ['/', '/facts', '/agents']);
});

test('the deploy is live once the sitemap has the new dates', () => {
  const live = (now: Record<string, string>) => sitemap(new URL(origin), Object.keys(now), now);
  assert.equal(isLive(live(dates), ['/', '/facts'], dates), true);
  assert.equal(isLive(live({ ...dates, '/facts': '2026-12-21' }), ['/', '/facts'], dates), false);
  assert.equal(isLive('', ['/'], dates), false);
});

test('the key file holds the key', () => {
  assert.equal(readFileSync(join(import.meta.dirname, '../public', `${key}.txt`), 'utf8'), key);
});
