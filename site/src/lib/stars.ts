// How the site writes a star count.

/** A star count as people write it: 840, 1.2k, 12k. Rounds down, so it never overstates. */
export function formatStars(n: number): string {
  if (n < 1000) return String(n);
  const k = n / 1000;
  return `${k < 10 ? Math.floor(k * 10) / 10 : Math.floor(k)}k`;
}
