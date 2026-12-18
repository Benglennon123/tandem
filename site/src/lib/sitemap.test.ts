// Runs with `pnpm test`, on Node's own test runner.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { pagePath, robots, sitemap } from './sitemap.ts';

const site = new URL('https://tandem-browser.com');

test('page files map to their paths', () => {
  assert.equal(pagePath('./index.astro'), '/');
  assert.equal(pagePath('./how-it-works.astro'), '/how-it-works');
  assert.equal(pagePath('./docs/index.astro'), '/docs');
});

test('error pages and private routes are left out', () => {
  assert.equal(pagePath('./404.astro'), null);
  assert.equal(pagePath('./_draft.astro'), null);
  assert.equal(pagePath('./updates/[file].astro'), null);
});

test('the sitemap lists absolute URLs in order', () => {
  const xml = sitemap(site, ['/start', '/']);
  const locs = [...xml.matchAll(/<loc>(.+?)<\/loc>/g)].map((m) => m[1]);
  assert.deepEqual(locs, ['https://tandem-browser.com/', 'https://tandem-browser.com/start']);
});

test('robots.txt points at the sitemap', () => {
  assert.match(robots(site), /Sitemap: https:\/\/tandem-browser\.com\/sitemap\.xml/);
});

test('robots.txt lets AI search crawlers in', () => {
  const text = robots(site);
  for (const bot of ['OAI-SearchBot', 'ChatGPT-User', 'PerplexityBot', 'Claude-SearchBot', 'Claude-User', 'Bingbot']) {
    assert.match(text, new RegExp(`^User-agent: ${bot}$`, 'm'));
  }
  assert.doesNotMatch(text, /Disallow/);
});
