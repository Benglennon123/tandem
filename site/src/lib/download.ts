// Where a press on a download button goes.

/** The start page, keeping the link's own parameters. On a Mac, `download` starts the file. */
export function startPath(params: URLSearchParams, userAgent: string | null): string {
  const next = new URLSearchParams(params);
  next.delete('download');
  if (userAgent?.includes('Macintosh')) next.set('download', '1');
  const query = next.toString();
  return query ? `/start?${query}` : '/start';
}
