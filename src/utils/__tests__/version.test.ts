import { describe, it, expect } from 'vitest';
import { compareVersions, pickLatestVersionRow } from '../version';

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

describe('compareVersions with more than three parts', () => {
  it('compares a fourth part', () => {
    expect(compareVersions('1.2.3.5', '1.2.3.4')).toBeGreaterThan(0);
    expect(compareVersions('1.2.3', '1.2.3.0')).toBe(0);
  });
});

describe('pickLatestVersionRow', () => {
  it('picks the highest version even when an older one was uploaded later', () => {
    const rows = [
      { version: '1.1.0', created_at: '2026-03-01' },
      { version: '1.2.0', created_at: '2026-02-01' },
      { version: '1.0.9', created_at: '2026-04-01' },
    ];
    expect(pickLatestVersionRow(rows)?.version).toBe('1.2.0');
  });

  it('breaks ties and unreadable versions by created_at', () => {
    expect(
      pickLatestVersionRow([
        { version: '1.0.0', created_at: '2026-01-01' },
        { version: '1.0.0', created_at: '2026-02-01' },
      ])?.created_at,
    ).toBe('2026-02-01');
    expect(
      pickLatestVersionRow([
        { version: 'final', created_at: '2026-01-01' },
        { version: 'beta', created_at: '2026-02-01' },
      ])?.version,
    ).toBe('beta');
  });

  it('returns null without rows', () => {
    expect(pickLatestVersionRow([])).toBeNull();
    expect(pickLatestVersionRow(undefined)).toBeNull();
  });
});
