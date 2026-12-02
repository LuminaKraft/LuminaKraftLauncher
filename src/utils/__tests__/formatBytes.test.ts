import { describe, it, expect } from 'vitest';
import { formatBytes } from '../formatBytes';

describe('formatBytes', () => {
  it('shows zero for empty or invalid input', () => {
    expect(formatBytes(0)).toBe('0 Bytes');
    expect(formatBytes(undefined)).toBe('0 Bytes');
    expect(formatBytes(null)).toBe('0 Bytes');
    expect(formatBytes(NaN)).toBe('0 Bytes');
    expect(formatBytes(-5)).toBe('0 Bytes');
  });

  it('uses 1024 steps and trims trailing zeros', () => {
    expect(formatBytes(1)).toBe('1 Bytes');
    expect(formatBytes(1024)).toBe('1 KB');
    expect(formatBytes(1536)).toBe('1.5 KB');
    expect(formatBytes(5 * 1024 * 1024)).toBe('5 MB');
    expect(formatBytes(1024 ** 3)).toBe('1 GB');
  });

  it('respects the number of decimals', () => {
    expect(formatBytes(1234567, 1)).toBe('1.2 MB');
    expect(formatBytes(1234567, 0)).toBe('1 MB');
  });
});
