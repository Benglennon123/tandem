// Runs with `pnpm test`, on Node's own test runner.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readdirSync } from 'node:fs';
import { pagePath, robots, sitemap } from './sitemap.ts';
import { updated } from '../data/updated.ts';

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

test('a known date becomes lastmod', () => {
  const xml = sitemap(site, ['/', '/start'], { '/start': '2026-12-16' });
  assert.match(xml, /<loc>https:\/\/tandem-browser\.com\/start<\/loc><lastmod>2026-12-16<\/lastmod>/);
  assert.match(xml, /<loc>https:\/\/tandem-browser\.com\/<\/loc><\/url>/);
});

test('every lastmod is a real date, not in the future, for a page that exists', () => {
  const pages = new Set(
    readdirSync(new URL('../pages/', import.meta.url), { recursive: true })
      .map((file) => pagePath(`./${String(file)}`))
      .filter((path): path is string => path !== null && !path.includes('.')),
  );
  for (const [path, date] of Object.entries(updated)) {
    assert.match(date, /^\d{4}-\d{2}-\d{2}$/, path);
    assert.ok(new Date(date) <= new Date(), `${path} is dated in the future`);
    assert.ok(pages.has(path), `${path} has a date but no page`);
  }
});

test('robots.txt lets AI search crawlers in', () => {
  const text = robots(site);
  for (const bot of ['OAI-SearchBot', 'ChatGPT-User', 'PerplexityBot', 'Claude-SearchBot', 'Claude-User', 'Bingbot']) {
    assert.match(text, new RegExp(`^User-agent: ${bot}$`, 'm'));
  }
  assert.doesNotMatch(text, /Disallow/);
});
