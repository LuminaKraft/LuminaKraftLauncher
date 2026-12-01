import { describe, it, expect } from 'vitest';
import { compareVersions } from '../version';

describe('compareVersions', () => {
  it('compares prerelease numbers as numbers', () => {
    expect(compareVersions('0.1.11-beta.10', '0.1.11-beta.9')).toBeGreaterThan(0);
    expect(compareVersions('0.1.11-beta.2', '0.1.11-beta.1')).toBeGreaterThan(0);
  });

  it('puts a release after its prereleases and before the next version', () => {
    expect(compareVersions('0.1.11', '0.1.11-beta.5')).toBeGreaterThan(0);
    expect(compareVersions('0.1.11-beta.1', '0.1.10')).toBeGreaterThan(0);
    expect(compareVersions('0.1.10-beta.2', '0.1.10')).toBeLessThan(0);
  });

  it('orders alpha < beta < rc and ignores a leading v', () => {
    expect(compareVersions('0.1.11-alpha.3', '0.1.11-beta.1')).toBeLessThan(0);
    expect(compareVersions('0.1.11-rc.1', '0.1.11-beta.9')).toBeGreaterThan(0);
    expect(compareVersions('v0.1.11-beta.2', '0.1.11-beta.2')).toBe(0);
    expect(compareVersions('0.2.0', '0.1.99')).toBeGreaterThan(0);
  });
});
