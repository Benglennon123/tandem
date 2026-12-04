// Runs with `pnpm test`, on Node's own test runner.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { appcastUrl, downloadUrl, updateUrl } from './releases.ts';

const PRIVATE = 'https://github.com/Benglennon123/tandem-releases/releases';
const PUBLIC = 'https://github.com/Benglennon123/tandem/releases';

test('the feed and the disk image come from the latest release', () => {
  assert.equal(appcastUrl(PRIVATE), `${PRIVATE}/latest/download/appcast.xml`);
  assert.equal(downloadUrl(PUBLIC), `${PUBLIC}/latest/download/tandem.dmg`);
});

test('an archive goes to the tag of its version', () => {
  assert.equal(
    updateUrl(PRIVATE, 'tandem-0.2.0.zip'),
    `${PRIVATE}/download/v0.2.0/tandem-0.2.0.zip`,
  );
  assert.equal(
    updateUrl(PUBLIC, 'tandem-10.20.300.zip'),
    `${PUBLIC}/download/v10.20.300/tandem-10.20.300.zip`,
  );
});

test('a delta goes to the latest release', () => {
  assert.equal(
    updateUrl(PRIVATE, 'tandem1204-1180.delta'),
    `${PRIVATE}/latest/download/tandem1204-1180.delta`,
  );
});

test('a trailing slash on the releases URL makes no difference', () => {
  assert.equal(appcastUrl(`${PRIVATE}/`), appcastUrl(PRIVATE));
  assert.equal(updateUrl(`${PRIVATE}//`, 'tandem-0.2.0.zip'), updateUrl(PRIVATE, 'tandem-0.2.0.zip'));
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
    assert.equal(updateUrl(PRIVATE, file), undefined, file);
  }
});
