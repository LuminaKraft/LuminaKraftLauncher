/**
 * Compares launcher versions like 0.1.11, 0.1.11-beta.2 or v0.1.11-alpha.10.
 * Returns > 0 when `a` is newer, < 0 when older, 0 when equal.
 *
 * Follows semver: a release is newer than its prereleases, and prerelease parts are
 * compared one by one, numbers as numbers (beta.10 > beta.9; plain text comparison
 * said the opposite, so beta.9 never offered beta.10).
 */
export function compareVersions(a: string, b: string): number {
  const [aBase, aPre] = splitVersion(a);
  const [bBase, bPre] = splitVersion(b);

  // Every numeric part counts (1.0.0.1 vs 1.0.0.2), not just major.minor.patch
  for (let i = 0; i < Math.max(aBase.length, bBase.length); i++) {
    const diff = (aBase[i] || 0) - (bBase[i] || 0);
    if (diff !== 0) return diff;
  }

  if (!aPre && !bPre) return 0;
  if (!aPre) return 1;
  if (!bPre) return -1;

  const aParts = aPre.split('.');
  const bParts = bPre.split('.');
  for (let i = 0; i < Math.max(aParts.length, bParts.length); i++) {
    const x = aParts[i];
    const y = bParts[i];
    if (x === undefined) return -1;
    if (y === undefined) return 1;
    const xNum = /^\d+$/.test(x);
    const yNum = /^\d+$/.test(y);
    if (xNum && yNum) {
      const diff = Number(x) - Number(y);
      if (diff !== 0) return diff;
    } else if (xNum !== yNum) {
      // Numbers sort before words
      return xNum ? -1 : 1;
    } else if (x !== y) {
      return x < y ? -1 : 1;
    }
  }
  return 0;
}

function splitVersion(version: string): [number[], string] {
  const clean = version.trim().replace(/^v/, '');
  const dash = clean.indexOf('-');
  const base = dash === -1 ? clean : clean.slice(0, dash);
  const pre = dash === -1 ? '' : clean.slice(dash + 1);
  return [base.split('.').map(n => Number(n) || 0), pre];
}

/**
 * Picks the newest row by version number, not by upload time: an older release
 * published later (a hotfix branch, a re-upload) must not become "the latest".
 * Ties and rows with an unreadable version fall back to `created_at`.
 */
export function pickLatestVersionRow<T extends { version?: string | null; created_at?: string | null }>(
  rows: readonly T[] | null | undefined,
): T | null {
  if (!rows || rows.length === 0) return null;
  const byDate = (a: T, b: T) => (b.created_at || '').localeCompare(a.created_at || '');
  return [...rows].sort((a, b) => {
    const hasA = !!a.version && /\d/.test(a.version);
    const hasB = !!b.version && /\d/.test(b.version);
    if (hasA && hasB) {
      const diff = compareVersions(b.version as string, a.version as string);
      if (diff !== 0) return diff;
    }
    return byDate(a, b);
  })[0];
}
