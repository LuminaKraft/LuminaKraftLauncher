/** Upper bounds documented on `UserSettings` (types/launcher.ts). */
export const MAX_CONCURRENT_DOWNLOADS = 20;
export const MAX_CONCURRENT_WRITES = 50;

/**
 * A parallelism setting as Rust expects it: a whole number between 1 and `max`,
 * or `null` so Rust keeps its own default (10). Values saved by older versions or
 * edited by hand can be anything, so out-of-range numbers are clamped.
 */
export function concurrencySetting(value: unknown, max: number): number | null {
  if (typeof value !== 'number' || !Number.isFinite(value)) return null;
  return Math.min(max, Math.max(1, Math.round(value)));
}
