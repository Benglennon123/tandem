// The repo's star count, read once at build time so the page ships no JavaScript for it.
// While the repo is private GitHub answers 404 and this gives null, so callers show a
// plain "Star on GitHub" instead. Set GITHUB_TOKEN to read it anyway.
import { repo } from './links';

let cached: Promise<number | null> | undefined;

/** The repo's stars, or null when GitHub can't say. Never throws. */
export function stars(): Promise<number | null> {
  cached ??= read();
  return cached;
}

async function read(): Promise<number | null> {
  const path = new URL(repo).pathname;
  const token = import.meta.env.GITHUB_TOKEN ?? process.env.GITHUB_TOKEN;
  try {
    const res = await fetch(`https://api.github.com/repos${path}`, {
      headers: {
        accept: 'application/vnd.github+json',
        'user-agent': 'tandem-site',
        ...(token ? { authorization: `Bearer ${token}` } : {}),
      },
      signal: AbortSignal.timeout(4000),
    });
    if (!res.ok) return null;
    const body = (await res.json()) as { stargazers_count?: unknown };
    return typeof body.stargazers_count === 'number' ? body.stargazers_count : null;
  } catch {
    return null;
  }
}
