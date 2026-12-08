// Runs with `pnpm test`, on Node's own test runner. Vercel fails a deploy when its ignored
// build step exits with anything but 0 (skip) or 1 (build), so every case checks the code.
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, test } from 'node:test';

const SCRIPT = join(import.meta.dirname, 'vercel-ignore.sh');
const repo = mkdtempSync(join(tmpdir(), 'vercel-ignore-'));
const site = join(repo, 'site');
after(() => rmSync(repo, { recursive: true, force: true }));

function git(...args: string[]): string {
  return execFileSync('git', args, { cwd: repo, encoding: 'utf8' }).trim();
}

function commit(path: string, text: string): string {
  writeFileSync(join(repo, path), text);
  git('add', '-A');
  git('-c', 'user.name=test', '-c', 'user.email=test@example.com', 'commit', '-qm', path);
  return git('rev-parse', 'HEAD');
}

function ignoreStep(previous?: string): number | null {
  const env: NodeJS.ProcessEnv = { ...process.env };
  delete env.VERCEL_GIT_PREVIOUS_SHA;
  if (previous) env.VERCEL_GIT_PREVIOUS_SHA = previous;
  return spawnSync('bash', [SCRIPT], { cwd: site, env, stdio: 'ignore' }).status;
}

git('init', '-q');
mkdirSync(site);
const first = commit('site/page.txt', 'one');
const outside = commit('README.md', 'outside the site');

test('a change outside site/ skips the deploy', () => {
  assert.equal(ignoreStep(first), 0);
});

test('a change under site/ deploys', () => {
  commit('site/page.txt', 'two');
  assert.equal(ignoreStep(outside), 1);
});

test('a previous commit missing from the clone deploys, not fails', () => {
  assert.equal(ignoreStep('0123456789abcdef0123456789abcdef01234567'), 1);
});

test('a first deploy compares with the parent commit', () => {
  assert.equal(ignoreStep(), 1);
});
