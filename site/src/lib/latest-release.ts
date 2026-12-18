// The newest release's version, for the facts page, llms.txt and structured data.
// Read from GitHub when the site builds. If GitHub does not answer in time, the build
// falls back to the version the memory benchmark measured, so it never fails on this.
import { repo } from './links.ts';

const api = repo.replace('https://github.com/', 'https://api.github.com/repos/');
let cached: Promise<string | undefined> | undefined;

/** The newest release's version, such as `0.2.6`, or `fallback` if GitHub can't say. */
export function latestVersion(fallback: string | undefined): Promise<string | undefined> {
  cached ??= fetch(`${api}/releases/latest`, {
    headers: { Accept: 'application/vnd.github+json' },
    signal: AbortSignal.timeout(5000),
  })
    .then(async (response) => (response.ok ? versionOf(await response.json()) : undefined))
    .catch(() => undefined);
  return cached.then((version) => version ?? fallback);
}

/** The version in a GitHub release, from its `v<version>` tag. */
export function versionOf(release: unknown): string | undefined {
  const tag = (release as { tag_name?: unknown } | null)?.tag_name;
  return typeof tag === 'string' ? /^v?([0-9]+\.[0-9]+\.[0-9]+)$/.exec(tag)?.[1] : undefined;
}
