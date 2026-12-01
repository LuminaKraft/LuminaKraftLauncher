import { describe, it, expect } from 'vitest';
import { concurrencySetting, MAX_CONCURRENT_DOWNLOADS, MAX_CONCURRENT_WRITES } from '../concurrency';

describe('concurrencySetting', () => {
  it('passes valid values through', () => {
    expect(concurrencySetting(1, MAX_CONCURRENT_DOWNLOADS)).toBe(1);
    expect(concurrencySetting(10, MAX_CONCURRENT_DOWNLOADS)).toBe(10);
    expect(concurrencySetting(50, MAX_CONCURRENT_WRITES)).toBe(50);
  });

  it('returns null when missing so Rust keeps its default', () => {
    expect(concurrencySetting(undefined, MAX_CONCURRENT_DOWNLOADS)).toBeNull();
    expect(concurrencySetting(null, MAX_CONCURRENT_DOWNLOADS)).toBeNull();
    expect(concurrencySetting(Number.NaN, MAX_CONCURRENT_DOWNLOADS)).toBeNull();
    expect(concurrencySetting('8', MAX_CONCURRENT_DOWNLOADS)).toBeNull();
  });

  it('clamps out-of-range and fractional values', () => {
    expect(concurrencySetting(0, MAX_CONCURRENT_DOWNLOADS)).toBe(1);
    expect(concurrencySetting(-5, MAX_CONCURRENT_DOWNLOADS)).toBe(1);
    expect(concurrencySetting(99, MAX_CONCURRENT_DOWNLOADS)).toBe(20);
    expect(concurrencySetting(99, MAX_CONCURRENT_WRITES)).toBe(50);
    expect(concurrencySetting(4.6, MAX_CONCURRENT_DOWNLOADS)).toBe(5);
  });
});
