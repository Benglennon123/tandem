// Where each release file lives on GitHub Releases. See docs/releasing.md, Hosting.
//
// `RELEASES_URL` is a repo's releases page, such as
// https://github.com/<owner>/<repo>/releases. Every release is its own tag, v<version>.
// Builds only ever know the site's URLs, so the repo can change without a new app.

/** The update feed: the newest release's appcast, which lists every version. */
export function appcastUrl(releases: string): string {
  return `${trim(releases)}/latest/download/appcast.xml`;
}

/** The disk image for first installs. Every release carries it as `tandem.dmg`. */
export function downloadUrl(releases: string): string {
  return `${trim(releases)}/latest/download/tandem.dmg`;
}

// An archive is tandem-<version>.zip. A delta is tandem<new build>-<old build>.delta.
const ARCHIVE = /^tandem-([0-9]+\.[0-9]+\.[0-9]+)\.zip$/;
const DELTA = /^tandem[0-9]+-[0-9]+\.delta$/;

/**
 * Where an update file the appcast names lives, or undefined for any other name.
 *
 * An archive names its version, so it goes to its own tag and stays right while a
 * newer release goes up. A delta names build numbers, not a version, and is made by
 * the release it updates to. Only the newest release's deltas are ever offered, so a
 * delta goes to the latest release. If one goes missing, Sparkle falls back to the
 * full archive.
 */
export function updateUrl(releases: string, file: string): string | undefined {
  const archive = ARCHIVE.exec(file);
  if (archive) return `${trim(releases)}/download/v${archive[1]}/${file}`;
  if (DELTA.test(file)) return `${trim(releases)}/latest/download/${file}`;
  return undefined;
}

function trim(url: string): string {
  return url.replace(/\/+$/, '');
}
