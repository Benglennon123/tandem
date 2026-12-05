// Runs with `pnpm test`, on Node's own test runner.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { appcastUrl, downloadUrl, updateUrl } from './releases.ts';

const RELEASES = 'https://github.com/Benglennon123/tandem/releases';

test('the feed and the disk image come from the latest release', () => {
  assert.equal(appcastUrl(RELEASES), `${RELEASES}/latest/download/appcast.xml`);
  assert.equal(downloadUrl(RELEASES), `${RELEASES}/latest/download/tandem.dmg`);
});

test('an archive goes to the tag of its version', () => {
  assert.equal(
    updateUrl(RELEASES, 'tandem-0.2.0.zip'),
    `${RELEASES}/download/v0.2.0/tandem-0.2.0.zip`,
  );
  assert.equal(
    updateUrl(RELEASES, 'tandem-10.20.300.zip'),
    `${RELEASES}/download/v10.20.300/tandem-10.20.300.zip`,
  );
});

test('a delta goes to the latest release', () => {
  assert.equal(
    updateUrl(RELEASES, 'tandem1204-1180.delta'),
    `${RELEASES}/latest/download/tandem1204-1180.delta`,
  );
});

test('a trailing slash on the releases URL makes no difference', () => {
  assert.equal(appcastUrl(`${RELEASES}/`), appcastUrl(RELEASES));
  assert.equal(updateUrl(`${RELEASES}//`, 'tandem-0.2.0.zip'), updateUrl(RELEASES, 'tandem-0.2.0.zip'));
});

test('any other name is not an update file', () => {
  for (const file of [
    'appcast.xml',
    'tandem.dmg',
    'tandem-0.2.zip',
    'tandem-0.2.0.dmg',
    'tandem-0.2.0-beta.zip',
    'tandem-v0.2.0.zip',
    'tandemabc-1.delta',
    '../tandem-0.2.0.zip',
    '',
  ]) {
    assert.equal(updateUrl(RELEASES, file), undefined, file);
  }
});
